use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::ImageFormat;
use url::Url;


const MAX_PREVIEW_WIDTH: u32 = 240;
const MAX_PREVIEW_HEIGHT: u32 = 140;
const MAX_PREVIEW_BYTES: usize = 40 * 1024;
const DEFAULT_JPEG_QUALITY: u8 = 72;
const MAX_SCREENSHOT_DECODE_DIM: u32 = 8192;
const MAX_SCREENSHOT_DECODE_ALLOC: u64 = 128 * 1024 * 1024;
const MAX_DOWNLOAD_FILENAME_CHARS: usize = 180;
const MAX_DOWNLOAD_EXT_CHARS: usize = 40;

pub fn map_resource_context(ctx: i32) -> &'static str {
    match ctx {
        1 => "document",
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        7 | 8 => "xmlhttprequest",
        11 => "websocket",
        14 => "ping",
        15 => "csp_report",
        _ => "other",
    }
}

/// Decodes JPEG or PNG preview bytes, downscales preserving aspect ratio to fit within `240x140`
/// using the fast `Triangle` filter, and encodes an RGB8 JPEG (quality ~72, <= 40 KB target).
pub fn resize_preview_jpeg(image_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if image_bytes.is_empty() {
        return Err("empty preview buffer".to_string());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(image_bytes))
        .with_guessed_format()
        .map_err(|err| format!("failed to guess preview format: {err}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SCREENSHOT_DECODE_DIM);
    limits.max_image_height = Some(MAX_SCREENSHOT_DECODE_DIM);
    limits.max_alloc = Some(MAX_SCREENSHOT_DECODE_ALLOC);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|err| format!("failed to decode preview image: {err}"))?;
    if img.width() == 0 || img.height() == 0 {
        return Err("preview image has zero dimensions".to_string());
    }

    let resized = if img.width() > MAX_PREVIEW_WIDTH || img.height() > MAX_PREVIEW_HEIGHT {
        img.resize(MAX_PREVIEW_WIDTH, MAX_PREVIEW_HEIGHT, FilterType::Triangle)
    } else {
        img
    };
    let rgb = resized.to_rgb8();

    for quality in [DEFAULT_JPEG_QUALITY, 50, 35] {
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
        encoder
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|err| format!("failed to encode preview JPEG: {err}"))?;
        if out.len() <= MAX_PREVIEW_BYTES || quality == 35 {
            return Ok(out);
        }
    }

    Err("failed to encode preview JPEG".to_string())
}

/// Decodes PNG bytes with bounded dimensions/allocation, downscales preserving aspect ratio
/// to fit within `max_w x max_h`, and returns premultiplied RGBA8 pixels ready for `tiny-skia`.
pub fn build_screenshot_preview_rgba(
    png_bytes: &[u8],
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if png_bytes.is_empty() || max_w == 0 || max_h == 0 {
        return None;
    }
    let mut reader = image::ImageReader::with_format(
        std::io::Cursor::new(png_bytes),
        ImageFormat::Png,
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SCREENSHOT_DECODE_DIM);
    limits.max_image_height = Some(MAX_SCREENSHOT_DECODE_DIM);
    limits.max_alloc = Some(MAX_SCREENSHOT_DECODE_ALLOC);
    reader.limits(limits);

    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    let resized = if img.width() > max_w || img.height() > max_h {
        img.resize(max_w, max_h, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let mut out = rgba.into_raw();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        if a == 255 {
            continue;
        }
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else {
            px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
        }
    }
    Some((w, h, out))
}

pub(super) fn encode_js_string(value: &str) -> String {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
    json.replace("</", "<\\/")
}

/// Builds an idempotent JS snippet that installs or replaces `<style id="__anvil_cosmetic">`.
pub fn build_cosmetic_inject_js(css: &str) -> String {
    let css_json = encode_js_string(css);
    format!(
        "(function(){{var id=\"__anvil_cosmetic\";var r=document.head||document.documentElement;if(!r)return;var s=document.getElementById(id);if(!s){{s=document.createElement(\"style\");s.id=id;r.appendChild(s);}}s.textContent={css_json};}})();"
    )
}

/// Removes the early document-start generic cosmetic stylesheet (`#__anvil_cosmetic_early`)
/// when `$generichide`, `$elemhide`, `@@` allow rules, or `#@#` exceptions apply on the page.
pub fn build_remove_early_cosmetic_js() -> &'static str {
    "(function(){var e=document.getElementById(\"__anvil_cosmetic_early\");if(e)e.remove();})();"
}

/// Removes both early and page-specific cosmetic stylesheets when cosmetic hiding is disabled
/// or suppressed on the current page.
pub fn build_remove_all_cosmetic_js() -> &'static str {
    "(function(){var e=document.getElementById(\"__anvil_cosmetic_early\");if(e)e.remove();var p=document.getElementById(\"__anvil_cosmetic\");if(p)p.remove();})();"
}

/// Builds a document-start JS snippet for zero-FOUC generic cosmetic CSS and host-gated YouTube
/// mitigation while respecting paused domains and protected Google endpoints.
pub fn build_early_adblock_doc_created_js(
    generic_css: Option<&str>,
    yt_js: &str,
    yt_hosts: &[&str],
    protected_google: &[&str],
    paused_domains: &BTreeSet<String>,
) -> String {
    let mut skip: Vec<String> = protected_google
        .iter()
        .filter_map(|d| normalize_skip_domain(d))
        .collect();
    skip.extend(paused_domains.iter().filter_map(|d| normalize_skip_domain(d)));
    skip.sort();
    skip.dedup();
    let skip_json = serde_json::to_string(&skip).unwrap_or_else(|_| "[]".to_string());
    let yt_hosts_json = serde_json::to_string(yt_hosts).unwrap_or_else(|_| "[]".to_string());
    let css_inject = if let Some(css) = generic_css.filter(|c| !c.is_empty()) {
        let css_json = encode_js_string(css);
        format!(
            "function __anvilApplyEarlyCss(){{var r=document.head||document.documentElement;if(!r)return false;var id=\"__anvil_cosmetic_early\";var s=document.getElementById(id);if(!s){{s=document.createElement(\"style\");s.id=id;r.appendChild(s);}}s.textContent={css_json};return true;}}if(!__anvilApplyEarlyCss()){{var __anvilObs=new MutationObserver(function(){{if(__anvilApplyEarlyCss()){{__anvilObs.disconnect();}}}});__anvilObs.observe(document,{{childList:true,subtree:true}});}}"
        )
    } else {
        String::new()
    };

    format!(
        "(function(){{if(location.protocol!==\"http:\"&&location.protocol!==\"https:\")return;var rawH=(location.hostname||\"\").replace(/\\.+$/,\"\").toLowerCase();if(!rawH)return;var h=(rawH.indexOf(\"www.\")===0&&rawH.indexOf(\".\",4)!==-1)?rawH.slice(4):rawH;var skip={skip_json};for(var i=0;i<skip.length;i++){{var d=skip[i];if(rawH===d||h===d||(h.length>d.length&&h.slice(-d.length-1)===\".\"+d))return;}}{css_inject}var yt={yt_hosts_json};if(yt.indexOf(rawH)!==-1||yt.indexOf(h)!==-1){{{yt_js}}}}})();"
    )
}

fn normalize_skip_domain(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('.');
    let without_wild = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    if without_wild.is_empty() || without_wild.contains('*') || without_wild.contains("..") {
        return None;
    }
    let parsed = url::Host::parse(without_wild).ok()?;
    let lower = parsed.to_string().trim_end_matches('.').to_ascii_lowercase();
    let base = lower
        .strip_prefix("www.")
        .filter(|rest| rest.contains('.'))
        .unwrap_or(&lower);
    (!base.is_empty()).then(|| base.to_string())
}

/// Normalizes an HTTP/HTTPS URL into an ASCII origin string (`https://host[:port]`).
pub fn normalize_permission_origin(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let origin = parsed.origin().ascii_serialization();
    (!origin.is_empty() && origin != "null").then_some(origin)
}

/// Formats a popup native window title as `"<title> — <origin>"` so users always see
/// the real origin and cannot be misled by a hardcoded browser title.
pub fn format_popup_title(title: &str, url: &str) -> String {
    let clean_title = title.trim();
    let origin = normalize_permission_origin(url).or_else(|| {
        let trimmed = url.trim();
        trimmed
            .eq_ignore_ascii_case("about:blank")
            .then(|| "about:blank".to_string())
    });
    match (clean_title.is_empty(), origin) {
        (false, Some(orig)) => format!("{clean_title} — {orig}"),
        (true, Some(orig)) => orig,
        (false, None) => clean_title.to_string(),
        (true, None) => "AnvilBrowser".to_string(),
    }
}

/// Returns `true` for the strict allowlist of external protocols safe to hand off to
/// `ShellExecuteW("open")`. Rejects scripting, local file, and OS command schemes.
pub fn is_allowed_external_protocol(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    match parsed.scheme() {
        "mailto" | "tel" | "magnet" => !parsed.path().is_empty() || parsed.query().is_some(),
        "steam" => lower.starts_with("steam://") && has_non_empty_target(&parsed),
        "zoommtg" => lower.starts_with("zoommtg://") && has_non_empty_target(&parsed),
        "vscode" => lower.starts_with("vscode://") && has_non_empty_target(&parsed),
        "discord" => lower.starts_with("discord://") && has_non_empty_target(&parsed),
        "tg" => lower.starts_with("tg://") && has_non_empty_target(&parsed),
        _ => false,
    }
}

pub(super) fn has_non_empty_target(url: &Url) -> bool {
    url.host_str().is_some_and(|h| !h.is_empty())
        || (!url.path().is_empty() && url.path() != "/")
        || url.query().is_some()
}

/// Returns `true` for `COREWEBVIEW2_WEB_ERROR_STATUS` certificate errors (discriminants `1..=5`).
pub fn is_certificate_error_status(status: i32) -> bool {
    matches!(status, 1..=5)
}

/// Sanitizes a download filename by stripping directory components, invalid NTFS characters,
/// Unicode BiDi override/isolate controls, control characters, guarding Windows reserved device
/// names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`), and capping length to 180
/// chars while preserving extension.
pub fn sanitize_download_filename(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = leaf
        .chars()
        .filter(|&c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                && !matches!(
                    c,
                    '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
                )
                && !c.is_control()
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == ' ' || c == '.');
    let mut name = if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "download".to_string()
    } else {
        trimmed.to_string()
    };

    let base_before_first_dot = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if is_windows_reserved_device_name(&base_before_first_dot) {
        name.insert(0, '_');
    }

    cap_filename_preserving_extension(&name, MAX_DOWNLOAD_FILENAME_CHARS)
}

pub(super) fn is_windows_reserved_device_name(upper_stem: &str) -> bool {
    matches!(upper_stem, "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            upper_stem,
            "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

pub(super) fn cap_filename_preserving_extension(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_string();
    }
    let (stem, ext_with_dot) = split_filename_ext(name);
    if !ext_with_dot.is_empty() && ext_with_dot.chars().count() <= MAX_DOWNLOAD_EXT_CHARS {
        let budget = max_chars.saturating_sub(ext_with_dot.chars().count());
        let clipped_stem: String = stem.chars().take(budget).collect();
        let trimmed_stem = clipped_stem.trim_end_matches([' ', '.']);
        let final_stem = if trimmed_stem.is_empty() {
            "file"
        } else {
            trimmed_stem
        };
        format!("{final_stem}{ext_with_dot}")
    } else {
        let clipped: String = name.chars().take(max_chars).collect();
        let trimmed = clipped.trim_end_matches([' ', '.']);
        if trimmed.is_empty() {
            "download".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

pub(super) fn split_filename_ext(name: &str) -> (&str, &str) {
    if let Some(dot) = name.rfind('.') {
        if dot > 0 && dot + 1 < name.len() {
            return (&name[..dot], &name[dot..]);
        }
    }
    (name, "")
}

fn crdownload_sibling(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".crdownload");
    PathBuf::from(os)
}

fn download_paths_collide(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "kernel32")]
        extern "system" {
            fn CompareStringOrdinal(
                lp_string1: *const u16,
                cch_count1: i32,
                lp_string2: *const u16,
                cch_count2: i32,
                b_ignore_case: i32,
            ) -> i32;
        }

        const CSTR_EQUAL: i32 = 2;
        const EMPTY_UTF16: [u16; 1] = [0];

        let wa: Vec<u16> = a.as_os_str().encode_wide().collect();
        let wb: Vec<u16> = b.as_os_str().encode_wide().collect();
        let (Ok(len_a), Ok(len_b)) = (i32::try_from(wa.len()), i32::try_from(wb.len())) else {
            return a == b;
        };
        let ptr_a = if wa.is_empty() {
            EMPTY_UTF16.as_ptr()
        } else {
            wa.as_ptr()
        };
        let ptr_b = if wb.is_empty() {
            EMPTY_UTF16.as_ptr()
        } else {
            wb.as_ptr()
        };
        unsafe { CompareStringOrdinal(ptr_a, len_a, ptr_b, len_b, 1) == CSTR_EQUAL }
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn is_download_path_taken(candidate: &Path, reserved: &[PathBuf]) -> bool {
    candidate.exists()
        || crdownload_sibling(candidate).exists()
        || reserved.iter().any(|r| download_paths_collide(candidate, r))
}

/// Returns a non-colliding download target inside `dir`, auto-numbering duplicates as
/// `file (1).pdf`, `file (2).pdf`, etc.
pub fn deduplicate_download_path(dir: &Path, filename: &str) -> PathBuf {
    deduplicate_download_path_with_reserved(dir, filename, &[])
}

/// Returns a non-colliding download target inside `dir` while also avoiding active
/// `<candidate>.crdownload` partial files and currently reserved in-flight download paths.
pub fn deduplicate_download_path_with_reserved(
    dir: &Path,
    filename: &str,
    reserved: &[PathBuf],
) -> PathBuf {
    let safe = sanitize_download_filename(filename);
    let candidate = dir.join(&safe);
    if !is_download_path_taken(&candidate, reserved) {
        return candidate;
    }

    let (stem, ext_with_dot) = split_filename_ext(&safe);
    for n in 1..=9999u32 {
        let suffix = format!(" ({n})");
        let stem_budget = MAX_DOWNLOAD_FILENAME_CHARS
            .saturating_sub(suffix.chars().count() + ext_with_dot.chars().count());
        let clipped_stem: String = stem.chars().take(stem_budget).collect();
        let numbered = format!("{}{suffix}{ext_with_dot}", clipped_stem.trim_end_matches(' '));
        let path = dir.join(numbered);
        if !is_download_path_taken(&path, reserved) {
            return path;
        }
    }

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let suffix = format!(" ({ts})");
    let stem_budget = MAX_DOWNLOAD_FILENAME_CHARS
        .saturating_sub(suffix.chars().count() + ext_with_dot.chars().count());
    let clipped_stem: String = stem.chars().take(stem_budget).collect();
    dir.join(format!("{}{suffix}{ext_with_dot}", clipped_stem.trim_end_matches(' ')))
}

pub(super) fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Clears any active CSS Custom Highlight API find-in-page highlights and removes the
/// injected `#__anvil_find_style` element if present.
pub fn build_clear_find_highlights_js() -> &'static str {
    r#"(function(){try{if(typeof CSS!=='undefined'&&CSS.highlights){CSS.highlights.delete('anvil-find-all');}var st=document.getElementById('__anvil_find_style');if(st)st.remove();}catch(_){}})();"#
}

/// Builds an idempotent JS snippet that toggles Force Dark Mode CSS (`#__anvil_force_dark`)
/// on the current document while counter-inverting media elements.
pub fn build_force_dark_css_js(enable: bool) -> &'static str {
    if enable {
        r#"(function(){var id="__anvil_force_dark";var r=document.head||document.documentElement;if(!r)return;var s=document.getElementById(id);if(!s){s=document.createElement("style");s.id=id;r.appendChild(s);}s.textContent='html{filter:invert(0.92) hue-rotate(180deg)!important;background:#111!important;}img,video,canvas,picture,svg,iframe,[style*="background-image"]{filter:invert(1) hue-rotate(180deg)!important;}';})();"#
    } else {
        r#"(function(){var s=document.getElementById("__anvil_force_dark");if(s)s.remove();})();"#
    }
}

#[cfg(any(windows, test))]
pub(super) fn build_find_js(query: &str, forward: bool) -> String {
    if query.is_empty() {
        format!(
            "(function(){{try{{window.getSelection&&window.getSelection().removeAllRanges();}}catch(_){{}}}})();{}",
            build_clear_find_highlights_js()
        )
    } else {
        let encoded = encode_js_string(query);
        let backwards = if forward { "false" } else { "true" };
        format!("window.find({encoded},false,{backwards},true,false,false,false);")
    }
}

#[cfg(any(windows, test))]
pub(super) fn build_find_count_js(
    query: &str,
    backwards: bool,
    case_sensitive: bool,
    is_incremental: bool,
) -> String {
    if query.is_empty() {
        return format!(
            "(function(){{try{{window.getSelection&&window.getSelection().removeAllRanges();}}catch(_){{}}{}return JSON.stringify({{current:0,total:0}});}})();",
            build_clear_find_highlights_js()
        );
    }
    let q_json = encode_js_string(query);
    let bw = if backwards { "true" } else { "false" };
    let cs = if case_sensitive { "true" } else { "false" };
    let collapse = if is_incremental {
        "var sel0=window.getSelection&&window.getSelection();if(sel0&&sel0.rangeCount>0){sel0.collapseToStart();}"
    } else {
        ""
    };
    format!(
        r#"(function(){{try{{if(!document.body)return JSON.stringify({{current:0,total:0}});var q={q_json};var cs={cs};{collapse}var found=!!(window.find&&window.find(q,cs,{bw},true,false,false,false));var lc=function(s){{return s.replace(/\u0130/g,"i").toLowerCase();}};var nd=cs?q:lc(q);var full="";var nodes=[];var visited=0;var maxNodes=15000;var tw=document.createTreeWalker(document.body,NodeFilter.SHOW_TEXT,{{acceptNode:function(n){{var p=n.parentElement;if(!p)return 2;var t=p.tagName;if(t==="SCRIPT"||t==="STYLE"||t==="NOSCRIPT"||t==="TEMPLATE")return 2;if(p.hidden||(p.hasAttribute&&p.hasAttribute("hidden")))return 2;if(p.checkVisibility?!p.checkVisibility({{checkOpacity:false,checkVisibilityCSS:true}}):(p.offsetParent===null&&t!=="BODY"&&t!=="HTML"))return 2;return 1;}}}});var curNode;while((curNode=tw.nextNode())){{if(++visited>maxNodes)break;var v=curNode.nodeValue||"";if(!v)continue;nodes.push([curNode,full.length]);full+=v;}}var hay=cs?full:lc(full);var total=0;var pos=0;var selStart=-1;var sel=window.getSelection&&window.getSelection();if(found&&sel&&sel.rangeCount>0){{var sr=sel.getRangeAt(0);for(var i=0;i<nodes.length;i++){{if(nodes[i][0]===sr.startContainer){{selStart=nodes[i][1]+sr.startOffset;break;}}}}}}var cur=0;var canHl=(typeof CSS!=="undefined"&&CSS.highlights&&typeof Highlight!=="undefined");var ranges=[];var ni=0;if(nd.length>0){{while((pos=hay.indexOf(nd,pos))!==-1&&total<10000){{total++;if(selStart>=0&&pos<=selStart)cur=total;if(canHl&&ranges.length<500&&nodes.length>0){{while(ni+1<nodes.length&&nodes[ni+1][1]<=pos)ni++;var sn=nodes[ni][0];var so=Math.max(0,Math.min(pos-nodes[ni][1],(sn.nodeValue||"").length));var ep=pos+nd.length;var ej=ni;while(ej+1<nodes.length&&nodes[ej+1][1]<ep)ej++;var en=nodes[ej][0];var eo=Math.max(0,Math.min(ep-nodes[ej][1],(en.nodeValue||"").length));try{{var rg=document.createRange();rg.setStart(sn,so);rg.setEnd(en,eo);ranges.push(rg);}}catch(_){{}}}}pos+=Math.max(1,nd.length);}}if(total>0&&found&&cur===0)cur=1;}}if(canHl){{if(ranges.length>0){{var root=document.head||document.documentElement;if(root&&!document.getElementById("__anvil_find_style")){{var st=document.createElement("style");st.id="__anvil_find_style";st.textContent="::highlight(anvil-find-all){{background:rgba(250,204,21,0.42);color:inherit;}}";root.appendChild(st);}}CSS.highlights.set('anvil-find-all',new Highlight(...ranges));}}else{{CSS.highlights.delete('anvil-find-all');}}}}return JSON.stringify({{current:Math.min(cur,total),total:total}});}}catch(_){{return JSON.stringify({{current:0,total:0}});}}}})();"#
    )
}

/// Lightweight document-start script that tracks genuine user input inside `contenteditable`
/// editors so read-only / hydrated `contenteditable` pages (Notion, Slack, Discord, Confluence)
/// are not falsely flagged as dirty when idle.
#[cfg(any(windows, test))]
pub(super) fn build_dirty_edit_tracker_doc_created_js() -> &'static str {
    r#"(function(){if(window.__anvilEditTrackerInstalled)return;window.__anvilEditTrackerInstalled=true;window.__anvilUserEdited=false;var mark=function(ev){if(!ev||!ev.isTrusted)return;var t=ev.target;if(!t)return;if(t.isContentEditable||(t.closest&&t.closest('[contenteditable="true"],[contenteditable=""]'))){window.__anvilUserEdited=true;}};document.addEventListener("input",mark,true);document.addEventListener("beforeinput",mark,true);})();"#
}

#[cfg(any(windows, test))]
pub(super) fn build_sleep_probe_js() -> &'static str {
    r#"(function(){try{var sy=Number(window.scrollY||0);if(!isFinite(sy)||sy<0)sy=0;var dirty=false;var checked=0;var limit=200;var textTypes={"":1,"text":1,"email":1,"search":1,"url":1,"tel":1,"number":1};var userEdited=Boolean(window.__anvilUserEdited);var els=document.querySelectorAll('textarea,input,[contenteditable="true"],[contenteditable=""]');for(var i=0;i<els.length&&checked<limit;i++){var el=els[i];checked++;var tag=el.tagName;if(tag==="TEXTAREA"){if(el.value!==el.defaultValue&&(el.value||"").trim().length>0){dirty=true;break;}}else if(tag==="INPUT"){var tp=(el.getAttribute("type")||"").toLowerCase();if(!textTypes[tp])continue;if(el.value!==el.defaultValue&&(el.value||"").trim().length>0){dirty=true;break;}}else{if(!userEdited)continue;if((el.getAttribute("role")||"").toLowerCase()==="searchbox")continue;var txt=(el.innerText||"").trim();if(txt.length>0){dirty=true;break;}}}return JSON.stringify({scrollY:sy,formDirty:dirty});}catch(_){return JSON.stringify({scrollY:0,formDirty:false});}})();"#
}

#[cfg(any(windows, test))]
pub(super) fn parse_sleep_probe_json(raw: &str) -> (Option<f64>, bool) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return (None, false);
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return (None, false);
    };
    if let Some(num) = parsed.as_f64() {
        return (num.is_finite().then_some(num).filter(|&v| v >= 0.0), false);
    }
    let obj = if let Some(inner_str) = parsed.as_str() {
        match serde_json::from_str::<serde_json::Value>(inner_str) {
            Ok(v) => v,
            Err(_) => return (None, false),
        }
    } else {
        parsed
    };
    let scroll_y = obj
        .get("scrollY")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let form_dirty = obj
        .get("formDirty")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    (scroll_y, form_dirty)
}

#[cfg(any(windows, test))]
pub(super) fn should_abort_sleep_for_dirty_form(force: bool, form_dirty: bool) -> bool {
    !force && form_dirty
}

/// Formats a timestamped screenshot PNG filename (`AnvilBrowser-Screenshot-YYYYMMDD-HHMMSS.png`).
pub fn format_screenshot_filename(
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
) -> String {
    format!(
        "AnvilBrowser-Screenshot-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}.png"
    )
}

/// Returns a non-colliding screenshot path inside `dir`, appending `-2`, `-3`, ... when a file
/// with the same timestamp already exists.
pub fn deduplicate_screenshot_path(dir: &Path, filename: &str) -> PathBuf {
    let safe = sanitize_download_filename(filename);
    let candidate = dir.join(&safe);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = split_filename_ext(&safe);
    let ext = if ext.is_empty() { ".png" } else { ext };
    for n in 2..=9999u32 {
        let path = dir.join(format!("{stem}-{n}{ext}"));
        if !path.exists() {
            return path;
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    dir.join(format!("{stem}-{ts}{ext}"))
}

/// Atomically reserves a non-colliding screenshot file in `dir` (`base.png`, `base-2.png`, ...)
/// with `create_new(true)` so concurrent saves in the same second never overwrite each other.
/// Removes the reserved file if writing or flushing fails.
pub fn write_screenshot_unique(dir: &Path, filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|err| format!("Klasör oluşturulamadı: {err}"))?;
    let safe = sanitize_download_filename(filename);
    let (stem, ext) = split_filename_ext(&safe);
    let ext = if ext.is_empty() { ".png" } else { ext };

    let mut attempt_path = dir.join(&safe);
    let mut file = None;
    for n in 1..=9999u32 {
        attempt_path = if n == 1 {
            dir.join(&safe)
        } else {
            dir.join(format!("{stem}-{n}{ext}"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&attempt_path)
        {
            Ok(f) => {
                file = Some(f);
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("Dosya oluşturulamadı: {err}")),
        }
    }
    let mut f = match file {
        Some(f) => f,
        None => {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            attempt_path = dir.join(format!("{stem}-{ts}{ext}"));
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&attempt_path)
                .map_err(|err| format!("Dosya oluşturulamadı: {err}"))?
        }
    };
    if let Err(err) = f.write_all(bytes).and_then(|()| f.flush()) {
        drop(f);
        let _ = std::fs::remove_file(&attempt_path);
        return Err(format!("Dosya yazılamadı: {err}"));
    }
    Ok(attempt_path)
}

#[cfg(any(windows, test))]
pub(super) fn parse_find_match_count_json(raw: &str) -> Option<(usize, usize)> {
    let parsed: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
    let obj = if let Some(inner_str) = parsed.as_str() {
        serde_json::from_str::<serde_json::Value>(inner_str).ok()?
    } else {
        parsed
    };
    let tot = obj.get("total")?.as_u64()?.min(1_000_000) as usize;
    let cur = obj.get("current")?.as_u64()?.min(1_000_000) as usize;
    Some((cur.min(tot), tot))
}

/// Returns `true` only for `http:`, `https:`, or `about:blank` URIs safe to open in a tab/popup.
pub(crate) fn is_safe_popup_or_tab_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    Url::parse(trimmed)
        .map(|parsed| matches!(parsed.scheme(), "http" | "https"))
        .unwrap_or(false)
}

/// Returns `true` for major OAuth / SSO / payment provider popup navigations or requests with
/// explicit popup window features (`HasPosition` or `HasSize`), ensuring `window.opener` is
/// preserved while rejecting unsafe schemes (`javascript:`, `file:`, `data:`, etc.).
pub fn is_oauth_or_popup_request(uri: &str, has_window_features: bool) -> bool {
    is_oauth_or_popup_request_ex(uri, has_window_features, false)
}

/// Extended version of [`is_oauth_or_popup_request`] that also treats user-initiated
/// `/oauth`, `/authorize`, `/checkout`, and 3D Secure navigations as managed popups.
pub fn is_oauth_or_popup_request_ex(
    uri: &str,
    has_window_features: bool,
    user_initiated: bool,
) -> bool {
    if !is_safe_popup_or_tab_uri(uri) {
        return false;
    }
    if has_window_features {
        return true;
    }
    let Ok(parsed) = Url::parse(uri.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let path = parsed.path().to_ascii_lowercase();

    if is_exact_or_subdomain(&lower, "accounts.google.com")
        || is_exact_or_subdomain(&lower, "oauth2.googleapis.com")
        || is_exact_or_subdomain(&lower, "login.microsoftonline.com")
        || is_exact_or_subdomain(&lower, "login.microsoft.com")
        || is_exact_or_subdomain(&lower, "login.live.com")
        || is_exact_or_subdomain(&lower, "account.live.com")
        || is_exact_or_subdomain(&lower, "login.windows.net")
        || is_exact_or_subdomain(&lower, "appleid.apple.com")
        || is_exact_or_subdomain(&lower, "idmsa.apple.com")
        || is_exact_or_subdomain(&lower, "auth0.com")
        || is_exact_or_subdomain(&lower, "okta.com")
        || is_exact_or_subdomain(&lower, "checkout.stripe.com")
        || is_exact_or_subdomain(&lower, "connect.stripe.com")
        || is_exact_or_subdomain(&lower, "hooks.stripe.com")
        || is_exact_or_subdomain(&lower, "cardinalcommerce.com")
    {
        return true;
    }
    if lower == "github.com" && (path == "/login/oauth" || path.starts_with("/login/oauth/")) {
        return true;
    }
    if is_exact_or_subdomain(&lower, "paypal.com")
        && (path.starts_with("/checkout")
            || path.starts_with("/signin")
            || path.starts_with("/connect")
            || path.starts_with("/cgi-bin/webscr")
            || path.starts_with("/webapps/"))
    {
        return true;
    }
    if is_exact_or_subdomain(&lower, "discord.com")
        && (path == "/oauth2"
            || path.starts_with("/oauth2/")
            || path == "/login"
            || path.starts_with("/login/"))
    {
        return true;
    }
    if is_exact_or_subdomain(&lower, "slack.com")
        && (path.starts_with("/oauth")
            || path.starts_with("/openid")
            || path.starts_with("/signin"))
    {
        return true;
    }
    if is_exact_or_subdomain(&lower, "steamcommunity.com")
        && (path.starts_with("/openid") || path.starts_with("/login"))
    {
        return true;
    }
    if is_exact_or_subdomain(&lower, "steampowered.com") && path.starts_with("/login") {
        return true;
    }
    if lower.starts_with("acs.") || lower.contains(".3ds.") || lower.contains("3dsecure") {
        return true;
    }

    if user_initiated {
        let has_popup_segment = path.split('/').any(|seg| {
            matches!(
                seg,
                "oauth" | "oauth2" | "authorize" | "checkout" | "3ds" | "3dsecure"
            )
        });
        if has_popup_segment {
            return true;
        }
    }

    false
}

#[cfg(any(windows, test))]
pub(crate) fn classify_document_request<'a>(
    req_url: &'a str,
    source_url: &'a str,
    pending_main_nav: Option<&str>,
    track_main_nav: bool,
) -> (&'static str, &'a str) {
    if !track_main_nav || is_about_blank_url(source_url) {
        return ("document", req_url);
    }
    if pending_main_nav.is_some_and(|pending| urls_equivalent(pending, req_url)) {
        ("document", req_url)
    } else {
        ("subdocument", source_url)
    }
}

#[cfg(any(windows, test))]
pub(super) fn urls_equivalent(a: &str, b: &str) -> bool {
    let at = a.trim();
    let bt = b.trim();
    if at == bt {
        return true;
    }
    match (Url::parse(at), Url::parse(bt)) {
        (Ok(mut ua), Ok(mut ub)) => {
            ua.set_fragment(None);
            ub.set_fragment(None);
            ua == ub
        }
        _ => false,
    }
}

#[cfg(any(windows, test))]
pub(super) fn is_http_or_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        || trimmed
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

#[cfg(any(windows, test))]
pub(super) fn is_valid_context_menu_link_uri(url: &str) -> bool {
    let trimmed = url.trim();
    is_http_or_https_url(trimmed)
        && Url::parse(trimmed)
            .is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https") && parsed.has_host())
}

#[cfg(any(windows, test))]
pub(super) fn normalize_context_menu_selection(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let capped: String = trimmed.chars().take(256).collect();
    let final_str = capped.trim();
    (!final_str.is_empty()).then(|| final_str.to_string())
}

#[cfg(any(windows, test))]
pub(super) fn generate_session_random_hex32() -> String {
    #[cfg(windows)]
    {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut core::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        let mut bytes = [0u8; 16];
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status >= 0 {
            let mut hex = String::with_capacity(32);
            for b in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{b:02x}");
            }
            return hex;
        }
    }
    generate_home_bridge_nonce()
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedPasswordCapture {
    pub(super) origin: String,
    pub(super) url: String,
    pub(super) username: String,
    pub(super) password: String,
}

#[cfg(any(windows, test))]
pub(super) fn parse_verified_password_capture_message(
    raw_json: &str,
    expected_nonce: &str,
    top_level_url: &str,
    message_source_url: &str,
) -> Option<ParsedPasswordCapture> {
    if expected_nonce.is_empty() {
        return None;
    }
    let top_trimmed = top_level_url.trim();
    let src_trimmed = message_source_url.trim();
    if !top_trimmed
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || !src_trimmed
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        return None;
    }
    let top_origin = normalize_permission_origin(top_trimmed)?;
    let src_origin = normalize_permission_origin(src_trimmed)?;
    if top_origin != src_origin || !top_origin.starts_with("https://") {
        return None;
    }

    let parsed: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let obj = parsed.as_object()?;
    if obj.get("type")?.as_str()? != "anvil_pw_capture" {
        return None;
    }
    let nonce = obj.get("nonce")?.as_str()?;
    if !constant_time_eq(nonce.as_bytes(), expected_nonce.as_bytes()) {
        return None;
    }
    let reported_origin = obj.get("origin")?.as_str()?;
    let norm_reported = normalize_permission_origin(reported_origin)?;
    if norm_reported != top_origin {
        return None;
    }

    let username = obj.get("username")?.as_str()?;
    let password = obj.get("password")?.as_str()?;
    if username.trim().is_empty()
        || username.len() > 256
        || password.is_empty()
        || password.len() > 256
    {
        return None;
    }

    let url = obj
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|u| {
            u.len() <= 2048
                && u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                && normalize_permission_origin(u).as_deref() == Some(top_origin.as_str())
        })
        .unwrap_or(top_trimmed)
        .to_string();

    Some(ParsedPasswordCapture {
        origin: top_origin,
        url,
        username: username.to_string(),
        password: password.to_string(),
    })
}

#[cfg(any(windows, test))]
pub(super) fn parse_verified_reader_closed_message(
    raw_json: &str,
    expected_nonce: &str,
    top_level_url: &str,
    message_source_url: &str,
) -> bool {
    if expected_nonce.is_empty() {
        return false;
    }
    let Some(top_origin) = normalize_permission_origin(top_level_url) else {
        return false;
    };
    let Some(src_origin) = normalize_permission_origin(message_source_url) else {
        return false;
    };
    if top_origin != src_origin {
        return false;
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return false;
    };
    let Some(obj) = parsed.as_object() else {
        return false;
    };
    if obj.get("type").and_then(|v| v.as_str()) != Some("anvil_reader_closed") {
        return false;
    }
    let Some(nonce) = obj.get("nonce").and_then(|v| v.as_str()) else {
        return false;
    };
    constant_time_eq(nonce.as_bytes(), expected_nonce.as_bytes())
}

fn sanitize_css_color(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 40 {
        return fallback.to_string();
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return trimmed.to_string();
        }
        return fallback.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if (lower.starts_with("rgb(") || lower.starts_with("rgba("))
        && trimmed.ends_with(')')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'(' | b')' | b',' | b'.' | b' ' | b'%'))
    {
        return trimmed.to_string();
    }
    fallback.to_string()
}

/// Builds a self-contained Readability-style Reader Mode JS snippet that extracts and sanitizes
/// main article content into a fixed full-viewport overlay (`#__anvil_reader_overlay`) styled with
/// the active Anvil theme colors. Never uses `innerHTML` and never reloads the page.
pub fn build_reader_mode_js(
    bg_hex: &str,
    surface_hex: &str,
    fg_hex: &str,
    muted_hex: &str,
    accent_hex: &str,
    border_hex: &str,
    nonce: &str,
) -> String {
    let bg = sanitize_css_color(bg_hex, "#121318");
    let surface = sanitize_css_color(surface_hex, "#1b1d24");
    let fg = sanitize_css_color(fg_hex, "#e8eaf0");
    let muted = sanitize_css_color(muted_hex, "#9ba3b4");
    let accent = sanitize_css_color(accent_hex, "#5b8cff");
    let border = sanitize_css_color(border_hex, "#2e3240");
    let nonce_json = encode_js_string(nonce);

    let css = format!(
        "#__anvil_reader_overlay{{position:fixed;inset:0;z-index:2147483647;background:{bg};color:{fg};overflow-y:auto;font-family:'Segoe UI',system-ui,-apple-system,sans-serif;line-height:1.75;font-size:18px;box-sizing:border-box;-webkit-font-smoothing:antialiased;}}\
#__anvil_reader_overlay *,#__anvil_reader_overlay *::before,#__anvil_reader_overlay *::after{{box-sizing:border-box;}}\
#__anvil_reader_overlay .ar-bar{{position:sticky;top:0;z-index:2;display:flex;align-items:center;justify-content:space-between;gap:12px;padding:10px 20px;background:{surface};border-bottom:1px solid {border};}}\
#__anvil_reader_overlay .ar-brand{{font-size:13px;color:{muted};white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:45vw;}}\
#__anvil_reader_overlay .ar-actions{{display:flex;align-items:center;gap:8px;flex-wrap:wrap;}}\
#__anvil_reader_overlay .ar-btn{{appearance:none;border:1px solid {border};background:{bg};color:{fg};border-radius:8px;padding:6px 11px;font-size:13px;font-weight:600;cursor:pointer;font-family:inherit;line-height:1.2;}}\
#__anvil_reader_overlay .ar-btn:hover{{border-color:{accent};color:{accent};}}\
#__anvil_reader_overlay .ar-btn-primary{{background:{accent};border-color:{accent};color:#ffffff;}}\
#__anvil_reader_overlay .ar-btn-primary:hover{{opacity:0.9;color:#ffffff;}}\
#__anvil_reader_overlay .ar-wrap{{max-width:680px;margin:0 auto;padding:36px 24px 80px;transition:max-width .15s ease;}}\
#__anvil_reader_overlay .ar-wrap.ar-wide{{max-width:860px;}}\
#__anvil_reader_overlay .ar-wrap.ar-serif{{font-family:Georgia,'Times New Roman',serif;}}\
#__anvil_reader_overlay .ar-title{{margin:0 0 12px;font-size:2em;line-height:1.25;font-weight:700;color:{fg};}}\
#__anvil_reader_overlay .ar-meta{{margin:0 0 28px;padding-bottom:16px;border-bottom:1px solid {border};font-size:14px;color:{muted};}}\
#__anvil_reader_overlay .ar-body h1,#__anvil_reader_overlay .ar-body h2,#__anvil_reader_overlay .ar-body h3,#__anvil_reader_overlay .ar-body h4{{margin:1.5em 0 .6em;line-height:1.3;color:{fg};}}\
#__anvil_reader_overlay .ar-body p{{margin:0 0 1.15em;}}\
#__anvil_reader_overlay .ar-body a{{color:{accent};text-decoration:underline;text-underline-offset:2px;}}\
#__anvil_reader_overlay .ar-body blockquote{{margin:1.2em 0;padding:10px 18px;border-left:3px solid {accent};background:{surface};border-radius:0 8px 8px 0;color:{muted};}}\
#__anvil_reader_overlay .ar-body pre{{overflow-x:auto;padding:14px 16px;background:{surface};border:1px solid {border};border-radius:8px;font-family:Consolas,'JetBrains Mono',monospace;font-size:0.86em;line-height:1.5;}}\
#__anvil_reader_overlay .ar-body code{{font-family:Consolas,'JetBrains Mono',monospace;font-size:0.88em;background:{surface};padding:1px 5px;border-radius:4px;}}\
#__anvil_reader_overlay .ar-body pre code{{background:transparent;padding:0;}}\
#__anvil_reader_overlay .ar-body img{{display:block;max-width:100%;height:auto;margin:1.4em auto;border-radius:8px;}}\
#__anvil_reader_overlay .ar-body figure{{margin:1.4em 0;}}\
#__anvil_reader_overlay .ar-body figcaption{{font-size:0.85em;color:{muted};text-align:center;margin-top:6px;}}\
#__anvil_reader_overlay .ar-body ul,#__anvil_reader_overlay .ar-body ol{{margin:0 0 1.2em;padding-left:1.6em;}}\
#__anvil_reader_overlay .ar-body li{{margin-bottom:0.4em;}}\
#__anvil_reader_overlay .ar-body hr{{border:0;border-top:1px solid {border};margin:2em 0;}}\
#__anvil_reader_overlay .ar-body table{{width:100%;border-collapse:collapse;margin:1.4em 0;font-size:0.9em;}}\
#__anvil_reader_overlay .ar-body th,#__anvil_reader_overlay .ar-body td{{border:1px solid {border};padding:8px 10px;text-align:left;}}\
#__anvil_reader_overlay .ar-body th{{background:{surface};}}"
    );
    let css_json = encode_js_string(&css);

    format!(
        r#"(function(){{try{{if(!document||!document.body)return;var __anvilWv=window.chrome&&window.chrome.webview;var postMsg=(__anvilWv&&typeof __anvilWv.postMessage==="function")?__anvilWv.postMessage.bind(__anvilWv):null;var NONCE={nonce_json};if(window.__anvilReaderEsc){{document.removeEventListener("keydown",window.__anvilReaderEsc,true);delete window.__anvilReaderEsc;}}var oldO=document.getElementById("__anvil_reader_overlay");if(oldO)oldO.remove();var oldS=document.getElementById("__anvil_reader_style");if(oldS)oldS.remove();var SKIP={{SCRIPT:1,STYLE:1,NOSCRIPT:1,TEMPLATE:1,NAV:1,ASIDE:1,FOOTER:1,HEADER:1,IFRAME:1,OBJECT:1,EMBED:1,SVG:1,CANVAS:1,FORM:1,INPUT:1,BUTTON:1,SELECT:1,TEXTAREA:1,DIALOG:1,VIDEO:1,AUDIO:1,SOURCE:1,MAP:1}};var BAD=/\b(nav|navbar|menu|sidebar|side-bar|aside|footer|header|comment|comments|cookie|consent|banner|advert|advertisement|ad-|ads|promo|popup|modal|related|recommend|share|social|newsletter|subscribe|breadcrumb|toolbar|pagination|widget)\b/i;var ALLOW={{H1:1,H2:1,H3:1,H4:1,H5:1,H6:1,P:1,BLOCKQUOTE:1,PRE:1,UL:1,OL:1,LI:1,DL:1,DT:1,DD:1,FIGURE:1,FIGCAPTION:1,HR:1,TABLE:1,THEAD:1,TBODY:1,TR:1,TH:1,TD:1,DETAILS:1,SUMMARY:1,STRONG:1,B:1,EM:1,I:1,U:1,S:1,CODE:1,KBD:1,MARK:1,SUB:1,SUP:1,SMALL:1,BR:1,Q:1,CITE:1,ABBR:1,TIME:1}};var VOID={{HR:1,BR:1,IMG:1}};function isBad(el){{if(!el||el.nodeType!==1)return true;if(SKIP[el.tagName])return true;if(el.hidden||el.getAttribute("aria-hidden")==="true")return true;var cn=typeof el.className==="string"?el.className:"";var id=el.id||"";if(id==="__anvil_reader_overlay")return true;if(BAD.test(cn+" "+id))return true;try{{var cs=window.getComputedStyle?window.getComputedStyle(el):null;if(cs&&(cs.display==="none"||cs.visibility==="hidden"))return true;}}catch(_){{}}return false;}}function safeUrl(raw){{if(!raw)return null;try{{var u=new URL(raw,location.href);if(u.protocol==="http:"||u.protocol==="https:")return u.href;}}catch(_){{}}return null;}}function scoreNode(el){{if(!el||SKIP[el.tagName])return -1;var pNodes=el.querySelectorAll("p,pre,blockquote,li");var textLen=0;var commas=0;var cap=Math.min(pNodes.length,300);for(var i=0;i<cap;i++){{var p=pNodes[i];if(p.closest&&p.closest("nav,aside,footer,header,form"))continue;var t=(p.textContent||"").trim();if(t.length<20)continue;textLen+=t.length;var m=t.match(/[,.;:]/g);if(m)commas+=m.length;}}if(textLen<120){{var rawT=(el.textContent||"").trim();if(rawT.length<200)return -1;textLen=rawT.length;}}var links=el.querySelectorAll("a");var linkLen=0;var lcap=Math.min(links.length,300);for(var j=0;j<lcap;j++){{linkLen+=(links[j].textContent||"").trim().length;}}var ld=textLen>0?linkLen/textLen:1;var score=textLen+commas*15;if(el.tagName==="ARTICLE")score+=600;else if(el.tagName==="MAIN"||el.getAttribute("role")==="main")score+=400;var cn=(typeof el.className==="string"?el.className:"")+" "+(el.id||"");if(BAD.test(cn))score-=500;if(ld>0.45)score*=0.25;return score;}}var cands=document.querySelectorAll("article,main,[role='main'],section,div");var best=null;var bestScore=-1;var maxC=Math.min(cands.length,400);for(var c=0;c<maxC;c++){{var s=scoreNode(cands[c]);if(s>bestScore){{bestScore=s;best=cands[c];}}}}if(!best||bestScore<120)best=document.body;var h1=best.querySelector("h1")||document.querySelector("h1");var ogTitle=document.querySelector('meta[property="og:title"]');var titleText=((h1&&h1.textContent)||(ogTitle&&ogTitle.getAttribute("content"))||document.title||location.hostname||"").trim();function buildClean(node,isRoot,inPre){{if(!node)return null;if(node.nodeType===3){{var val=node.nodeValue||"";if(!inPre&&!val.trim())return null;return document.createTextNode(val);}}if(node.nodeType!==1)return null;if(!isRoot&&isBad(node))return null;var tag=node.tagName;if(tag==="IMG"){{var src=safeUrl(node.currentSrc||node.getAttribute("src")||node.getAttribute("data-src")||"");if(!src)return null;if(node.naturalWidth>0&&node.naturalWidth<24&&node.naturalHeight>0&&node.naturalHeight<24)return null;var img=document.createElement("img");img.src=src;img.alt=node.getAttribute("alt")||"";img.loading="lazy";return img;}}if(tag==="A"){{var href=safeUrl(node.getAttribute("href")||"");var aEl=document.createElement(href?"a":"span");if(href){{aEl.href=href;aEl.target="_blank";aEl.rel="noopener noreferrer";}}for(var ai=0;ai<node.childNodes.length;ai++){{var ac=buildClean(node.childNodes[ai],false,inPre);if(ac)aEl.appendChild(ac);}}return aEl.childNodes.length?aEl:null;}}if(ALLOW[tag]){{if(tag==="H1"&&titleText&&(node.textContent||"").trim()===titleText)return null;var el=document.createElement(tag.toLowerCase());if(VOID[tag])return el;var nextPre=inPre||tag==="PRE";for(var bi=0;bi<node.childNodes.length;bi++){{var bc=buildClean(node.childNodes[bi],false,nextPre);if(bc)el.appendChild(bc);}}if(!el.childNodes.length)return null;return el;}}var frag=document.createDocumentFragment();for(var ci=0;ci<node.childNodes.length;ci++){{var cc=buildClean(node.childNodes[ci],false,inPre);if(cc)frag.appendChild(cc);}}return frag.childNodes.length?frag:null;}}var rootHead=document.head||document.documentElement;var styleEl=document.createElement("style");styleEl.id="__anvil_reader_style";styleEl.textContent={css_json};if(rootHead)rootHead.appendChild(styleEl);if(typeof window.__anvilReaderPrevOverflow!=="string"){{window.__anvilReaderPrevOverflow=document.documentElement.style.overflow||"";}}document.documentElement.style.overflow="hidden";var overlay=document.createElement("div");overlay.id="__anvil_reader_overlay";overlay.setAttribute("role","dialog");overlay.setAttribute("aria-label","Okuyucu Modu");var fontSize=18;var bar=document.createElement("div");bar.className="ar-bar";var brand=document.createElement("div");brand.className="ar-brand";brand.textContent=(location.hostname||"Anvil Okuyucu").replace(/^www\./,"");bar.appendChild(brand);var actions=document.createElement("div");actions.className="ar-actions";function mkBtn(label,cls,onClick){{var b=document.createElement("button");b.type="button";b.className=cls?"ar-btn "+cls:"ar-btn";b.textContent=label;b.addEventListener("click",onClick);actions.appendChild(b);return b;}}var wrap=document.createElement("div");wrap.className="ar-wrap";var readerClosed=false;function closeReader(){{if(readerClosed)return;readerClosed=true;if(window.__anvilReaderEsc){{document.removeEventListener("keydown",window.__anvilReaderEsc,true);delete window.__anvilReaderEsc;}}if(typeof window.__anvilReaderPrevOverflow==="string"){{document.documentElement.style.overflow=window.__anvilReaderPrevOverflow;delete window.__anvilReaderPrevOverflow;}}overlay.remove();styleEl.remove();if(postMsg&&NONCE){{try{{postMsg({{type:'anvil_reader_closed',nonce:NONCE}});}}catch(_){{}}}}}}mkBtn("A-","",function(){{fontSize=Math.max(14,fontSize-2);overlay.style.fontSize=fontSize+"px";}});mkBtn("A+","",function(){{fontSize=Math.min(28,fontSize+2);overlay.style.fontSize=fontSize+"px";}});mkBtn("Serif / Sans","",function(){{wrap.classList.toggle("ar-serif");}});mkBtn("Dar / Geniş","",function(){{wrap.classList.toggle("ar-wide");}});mkBtn("Orijinale Dön","ar-btn-primary",closeReader);bar.appendChild(actions);overlay.appendChild(bar);var hTitle=document.createElement("h1");hTitle.className="ar-title";hTitle.textContent=titleText||"Okuyucu Modu";wrap.appendChild(hTitle);var bodyEl=document.createElement("article");bodyEl.className="ar-body";var cleaned=buildClean(best,true,false);if(cleaned)bodyEl.appendChild(cleaned);var wordCount=((bodyEl.textContent||"").trim().split(/\s+/).filter(Boolean)).length;if(wordCount===0){{var emptyP=document.createElement("p");emptyP.textContent="Bu sayfada okunabilir makale içeriği bulunamadı.";bodyEl.appendChild(emptyP);}}var meta=document.createElement("div");meta.className="ar-meta";var mins=Math.max(1,Math.round(wordCount/200));meta.textContent=(location.hostname?location.hostname.replace(/^www\./,"")+" · ":"")+"~"+mins+" dk okuma";wrap.appendChild(meta);wrap.appendChild(bodyEl);overlay.appendChild(wrap);document.body.appendChild(overlay);window.__anvilReaderEsc=function(ev){{if(ev&&ev.key==="Escape")closeReader();}};document.addEventListener("keydown",window.__anvilReaderEsc,true);}}catch(_){{}}}})();"#
    )
}

/// Removes the active Reader Mode overlay (`#__anvil_reader_overlay`) and style element
/// (`#__anvil_reader_style`) and restores page scrolling cleanly without reloading.
pub fn build_exit_reader_mode_js() -> &'static str {
    r#"(function(){try{if(window.__anvilReaderEsc){document.removeEventListener("keydown",window.__anvilReaderEsc,true);delete window.__anvilReaderEsc;}if(typeof window.__anvilReaderPrevOverflow==="string"){document.documentElement.style.overflow=window.__anvilReaderPrevOverflow;delete window.__anvilReaderPrevOverflow;}var o=document.getElementById("__anvil_reader_overlay");if(o)o.remove();var s=document.getElementById("__anvil_reader_style");if(s)s.remove();}catch(_){}})();"#
}

/// Pauses any currently playing `<video>`/`<audio>` elements on the page; if none are playing,
/// plays the first `<video>`/`<audio>` element that has a media source.
pub fn build_toggle_media_playback_js() -> &'static str {
    r#"(function(){try{var list=Array.prototype.slice.call(document.querySelectorAll("video,audio"));var playing=[];for(var i=0;i<list.length;i++){var m=list[i];if(!m.paused&&!m.ended)playing.push(m);}if(playing.length>0){for(var j=0;j<playing.length;j++){try{playing[j].pause();}catch(_){}}return;}for(var k=0;k<list.length;k++){var cand=list[k];if(cand.currentSrc||cand.src||cand.srcObject||cand.readyState>=1||cand.querySelector("source[src]")){try{var p=cand.play();if(p&&typeof p.catch==="function")p.catch(function(){});}catch(_){}return;}}}catch(_){}})();"#
}

/// Toggles Picture-in-Picture on the largest visible ready `<video>` element on the page.
pub fn build_request_pip_js() -> &'static str {
    r#"(function(){try{if(document.pictureInPictureElement){if(typeof document.exitPictureInPicture==="function"){var ex=document.exitPictureInPicture();if(ex&&typeof ex.catch==="function")ex.catch(function(){});}return;}if(document.pictureInPictureEnabled===false)return;var vids=document.querySelectorAll("video");var best=null;var bestScore=-1;for(var i=0;i<vids.length;i++){var v=vids[i];if(v.readyState<1||v.disablePictureInPicture||typeof v.requestPictureInPicture!=="function")continue;var cs=window.getComputedStyle?window.getComputedStyle(v):null;if(cs&&(cs.display==="none"||cs.visibility==="hidden"||cs.opacity==="0"))continue;var r=v.getBoundingClientRect();if(r.width<2||r.height<2)continue;var area=r.width*r.height;var score=area+((!v.paused&&!v.ended)?1e9:0);if(score>bestScore){bestScore=score;best=v;}}if(best){var req=best.requestPictureInPicture();if(req&&typeof req.catch==="function")req.catch(function(){});}}catch(_){}})();"#
}

/// Returns `true` for empty URLs, `"about:blank"`, or fragment navigations `"about:blank#..."`
/// (case-insensitive) produced by `NavigateToString` internal pages.
pub fn is_about_blank_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("about:blank")
        || trimmed
            .get(..12)
            .is_some_and(|p| p.eq_ignore_ascii_case("about:blank#"))
}

/// Returns `true` for `data:text/html` base64 URLs emitted by WebView2 `NavigateToString`.
pub(super) fn is_navigate_to_string_data_url(uri: &str) -> bool {
    let trimmed = uri.trim();
    const PREFIX_UTF8: &str = "data:text/html;charset=utf-8;base64,";
    const PREFIX_PLAIN: &str = "data:text/html;base64,";
    trimmed
        .get(..PREFIX_UTF8.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX_UTF8))
        || trimmed
            .get(..PREFIX_PLAIN.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX_PLAIN))
}

#[cfg(any(windows, test))]
pub(super) fn update_home_flag_on_nav_starting(
    uri: &str,
    current_is_home: bool,
    pending_home_loads: u32,
) -> (bool, u32) {
    if is_about_blank_url(uri) {
        (current_is_home || pending_home_loads > 0, pending_home_loads)
    } else if is_navigate_to_string_data_url(uri) && pending_home_loads > 0 {
        (true, pending_home_loads - 1)
    } else {
        (false, 0)
    }
}

#[cfg(any(windows, test))]
pub(super) fn generate_home_bridge_nonce() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::BuildHasher;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NONCE_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let a = RandomState::new().hash_one((seq, 0u8));
    let b = RandomState::new().hash_one((seq, 1u8));
    format!("{a:016x}{b:016x}")
}

#[cfg(any(windows, test))]
pub(super) fn inject_home_bridge_nonce_script(html: &str, nonce: &str) -> String {
    let nonce_json = encode_js_string(nonce);
    let snippet = format!(
        r#"<script>(function(){{try{{var wv=window.chrome&&window.chrome.webview;if(!wv||typeof wv.postMessage!=="function")return;var send=wv.postMessage.bind(wv);var tok={nonce_json};var wrap=function(m){{var p=typeof m==="string"?m:JSON.stringify(m);return send(JSON.stringify({{__anvil_nonce:tok,__anvil_payload:p}}));}};try{{Object.defineProperty(wv,"postMessage",{{value:wrap,writable:false,configurable:false}});}}catch(_){{wv.postMessage=wrap;}}}}catch(_){{}}}})();</script>"#
    );
    let insert_at = find_bridge_script_insert_offset(html);
    let mut out = String::with_capacity(html.len() + snippet.len());
    out.push_str(&html[..insert_at]);
    out.push_str(&snippet);
    out.push_str(&html[insert_at..]);
    out
}

#[cfg(any(windows, test))]
fn find_bridge_script_insert_offset(html: &str) -> usize {
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i + 5 <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1..i + 5].eq_ignore_ascii_case(b"head")
            && bytes
                .get(i + 5)
                .is_some_and(|&b| b == b'>' || b.is_ascii_whitespace())
        {
            if let Some(gt_rel) = bytes[i + 5..].iter().position(|&b| b == b'>') {
                return i + 5 + gt_rel + 1;
            }
        }
        i += 1;
    }
    if let Some(first) = bytes.first().copied() {
        if first == b'<' {
            let trimmed_start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
            if bytes
                .get(trimmed_start..trimmed_start + 9)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"<!doctype"))
            {
                if let Some(gt_rel) = bytes[trimmed_start..].iter().position(|&b| b == b'>') {
                    return trimmed_start + gt_rel + 1;
                }
            }
        }
    }
    0
}

#[cfg(any(windows, test))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(any(windows, test))]
pub(super) fn unwrap_verified_home_message(
    raw_json: &str,
    expected_nonce: Option<&str>,
) -> Option<String> {
    let expected = expected_nonce.filter(|n| !n.is_empty())?;
    let parsed: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let obj = parsed.as_object()?;
    let nonce = obj.get("__anvil_nonce")?.as_str()?;
    if !constant_time_eq(nonce.as_bytes(), expected.as_bytes()) {
        return None;
    }
    let payload = obj.get("__anvil_payload")?.as_str()?;
    (!payload.is_empty()).then(|| payload.to_string())
}

#[cfg(any(windows, test))]
pub(super) fn is_allowed_home_message_source(is_home_page: bool, source_url: &str) -> bool {
    is_home_page && is_about_blank_url(source_url)
}

#[cfg(any(windows, test))]
pub(super) fn should_navigate_on_wake(current_url: &str, target_url: &str) -> bool {
    !target_url.is_empty() && !urls_equivalent(current_url, target_url)
}

pub(super) fn is_exact_or_subdomain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn download_paths_collide_matches_ntfs_unicode_ordinal_folding() {
        // NTFS $UpCase / CompareStringOrdinal folds Turkish non-ASCII case pairs.
        assert!(download_paths_collide(
            Path::new(r"C:\Downloads\Şablon.pdf"),
            Path::new(r"C:\Downloads\şablon.pdf")
        ));
        assert!(download_paths_collide(
            Path::new(r"C:\Downloads\Özet.pdf"),
            Path::new(r"C:\Downloads\özet.pdf")
        ));
        assert!(download_paths_collide(
            Path::new(r"C:\Downloads\İstatistik.xlsx"),
            Path::new(r"C:\Downloads\İSTATISTIK.XLSX")
        ));
        // Under NTFS ordinal $UpCase, U+0130 ('İ') does NOT fold to ASCII 'i'/'I'.
        assert!(!download_paths_collide(
            Path::new(r"C:\Downloads\İstatistik.xlsx"),
            Path::new(r"C:\Downloads\istatistik.xlsx")
        ));
        assert!(!download_paths_collide(
            Path::new(r"C:\Downloads\İstatistik.xlsx"),
            Path::new(r"C:\Downloads\İSTATİSTİK.XLSX")
        ));
        assert!(!download_paths_collide(
            Path::new(r"C:\Downloads\Şablon.pdf"),
            Path::new(r"C:\Downloads\Sablon.pdf")
        ));

        // Verify deduplication avoids colliding with reserved Turkish-cased path.
        let dir = Path::new(r"C:\NonExistentAnvilDlDir");
        let reserved = vec![dir.join("Şablon.pdf")];
        let dedup = deduplicate_download_path_with_reserved(dir, "şablon.pdf", &reserved);
        assert_eq!(dedup, dir.join("şablon (1).pdf"));
    }

    #[test]
    fn dirty_edit_tracker_requires_trusted_events() {
        let js = build_dirty_edit_tracker_doc_created_js();
        assert!(js.contains("if(!ev||!ev.isTrusted)return;"));
        assert!(js.contains("__anvilUserEdited"));
    }

    #[test]
    fn find_highlight_and_clear_scripts_use_css_custom_highlight_api() {
        let count_js = build_find_count_js("anvil", false, false, false);
        assert!(count_js.contains("CSS.highlights.set('anvil-find-all',new Highlight(...ranges))"));
        assert!(count_js.contains("__anvil_find_style"));
        assert!(count_js.contains("::highlight(anvil-find-all){background:rgba(250,204,21,0.42);color:inherit;}"));
        assert!(count_js.contains("ranges.length<500"));
        assert!(
            count_js.contains(r#"var lc=function(s){return s.replace(/\u0130/g,"i").toLowerCase();};"#),
            "must preserve UTF-16 length for Turkish U+0130"
        );
        assert!(count_js.contains("var nd=cs?q:lc(q);"));
        assert!(count_js.contains("var hay=cs?full:lc(full);"));

        let clear_js = build_clear_find_highlights_js();
        assert!(clear_js.contains("CSS.highlights.delete('anvil-find-all')"));
        assert!(clear_js.contains("__anvil_find_style"));

        let empty_find_js = build_find_js("", true);
        assert!(empty_find_js.contains("removeAllRanges"));
        assert!(empty_find_js.contains("CSS.highlights.delete('anvil-find-all')"));
        assert!(empty_find_js.contains("__anvil_find_style"));

        let empty_count_js = build_find_count_js("", false, false, false);
        assert!(empty_count_js.contains("CSS.highlights.delete('anvil-find-all')"));
    }

    #[test]
    fn build_force_dark_css_js_toggles_style_element() {
        let enable_js = build_force_dark_css_js(true);
        assert!(enable_js.contains("__anvil_force_dark"));
        assert!(enable_js.contains("filter:invert(0.92) hue-rotate(180deg)!important"));
        assert!(enable_js.contains("img,video,canvas,picture,svg,iframe"));

        let disable_js = build_force_dark_css_js(false);
        assert!(disable_js.contains("__anvil_force_dark"));
        assert!(disable_js.contains(".remove()"));
    }

    #[test]
    fn context_menu_link_and_selection_helpers_validate_and_cap() {
        assert!(is_valid_context_menu_link_uri("https://example.com/a?b=1"));
        assert!(is_valid_context_menu_link_uri("http://localhost:8080/test"));
        assert!(!is_valid_context_menu_link_uri("javascript:alert(1)"));
        assert!(!is_valid_context_menu_link_uri("data:text/html,hi"));
        assert!(!is_valid_context_menu_link_uri("http://"));
        assert!(!is_valid_context_menu_link_uri("anvil://home"));

        assert_eq!(normalize_context_menu_selection("   "), None);
        assert_eq!(
            normalize_context_menu_selection("  Rust WebView2  "),
            Some("Rust WebView2".to_string())
        );
        let long = "ş".repeat(300);
        let capped = normalize_context_menu_selection(&long).unwrap();
        assert_eq!(capped.chars().count(), 256);
    }

    #[test]
    fn password_capture_nonce_and_origin_verification_are_strict() {
        let n1 = generate_session_random_hex32();
        let n2 = generate_session_random_hex32();
        assert_eq!(n1.len(), 32);
        assert!(n1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(n1, n2);

        let valid_msg = serde_json::json!({
            "type": "anvil_pw_capture",
            "nonce": n1,
            "origin": "https://login.example.com",
            "url": "https://login.example.com/auth",
            "username": "alice@example.com",
            "password": " s3cret! "
        })
        .to_string();

        let parsed = parse_verified_password_capture_message(
            &valid_msg,
            &n1,
            "https://login.example.com/signin",
            "https://login.example.com/signin",
        )
        .expect("valid https capture must succeed");
        assert_eq!(parsed.origin, "https://login.example.com");
        assert_eq!(parsed.url, "https://login.example.com/auth");
        assert_eq!(parsed.username, "alice@example.com");
        assert_eq!(parsed.password, " s3cret! ");

        // Reject wrong nonce.
        assert!(parse_verified_password_capture_message(
            &valid_msg,
            &n2,
            "https://login.example.com/signin",
            "https://login.example.com/signin",
        )
        .is_none());

        // Reject plain HTTP.
        let http_msg = serde_json::json!({
            "type": "anvil_pw_capture",
            "nonce": n1,
            "origin": "http://login.example.com",
            "username": "alice",
            "password": "pw"
        })
        .to_string();
        assert!(parse_verified_password_capture_message(
            &http_msg,
            &n1,
            "http://login.example.com/signin",
            "http://login.example.com/signin",
        )
        .is_none());

        // Reject mismatched origin / cross-origin iframe spoofing.
        assert!(parse_verified_password_capture_message(
            &valid_msg,
            &n1,
            "https://other.example.com/signin",
            "https://other.example.com/signin",
        )
        .is_none());
        assert!(parse_verified_password_capture_message(
            &valid_msg,
            &n1,
            "https://login.example.com/signin",
            "https://evil-iframe.example.net/frame",
        )
        .is_none());

        // Reject empty or oversized username/password.
        let empty_user = serde_json::json!({
            "type": "anvil_pw_capture",
            "nonce": n1,
            "origin": "https://login.example.com",
            "username": "   ",
            "password": "pw"
        })
        .to_string();
        assert!(parse_verified_password_capture_message(
            &empty_user,
            &n1,
            "https://login.example.com/signin",
            "https://login.example.com/signin",
        )
        .is_none());

        let huge_pw = serde_json::json!({
            "type": "anvil_pw_capture",
            "nonce": n1,
            "origin": "https://login.example.com",
            "username": "alice",
            "password": "x".repeat(257)
        })
        .to_string();
        assert!(parse_verified_password_capture_message(
            &huge_pw,
            &n1,
            "https://login.example.com/signin",
            "https://login.example.com/signin",
        )
        .is_none());
    }

    #[test]
    fn reader_mode_and_media_scripts_are_sanitized_and_well_formed() {
        let reader_js = build_reader_mode_js(
            "#101216",
            "#181b22",
            "#f0f2f7",
            "#9aa3b2",
            "#4f8cff",
            "#2a2f3d",
            "reader-nonce-1234",
        );
        assert!(reader_js.contains("__anvil_reader_overlay"));
        assert!(reader_js.contains("__anvil_reader_style"));
        assert!(reader_js.contains("Orijinale Dön"));
        assert!(reader_js.contains("Serif / Sans"));
        assert!(reader_js.contains("Dar / Geniş"));
        assert!(reader_js.contains("postMsg({type:'anvil_reader_closed',nonce:NONCE})"));
        assert!(reader_js.contains("__anvilWv.postMessage.bind(__anvilWv)"));
        assert!(!reader_js.contains("innerHTML"));
        assert!(!reader_js.contains("outerHTML"));
        assert!(!reader_js.contains("insertAdjacentHTML"));

        // Injection attempt in color/nonce arguments must fall back / escape cleanly.
        let injected = build_reader_mode_js(
            "red;}</style><script>alert(1)</script>",
            "#111",
            "#eee",
            "#999",
            "#09f",
            "#333",
            "n\"</script>x",
        );
        assert!(!injected.contains("alert(1)"));
        assert!(!injected.contains("</script>"));

        let exit_js = build_exit_reader_mode_js();
        assert!(exit_js.contains("__anvil_reader_overlay"));
        assert!(exit_js.contains("__anvil_reader_style"));

        let media_js = build_toggle_media_playback_js();
        assert!(media_js.contains("video,audio"));
        assert!(media_js.contains(".pause()"));
        assert!(media_js.contains(".play()"));

        let pip_js = build_request_pip_js();
        assert!(pip_js.contains("exitPictureInPicture"));
        assert!(pip_js.contains("requestPictureInPicture"));
        assert!(pip_js.contains("readyState<1"));

        let rm_cosmetic = build_remove_all_cosmetic_js();
        assert!(rm_cosmetic.contains("__anvil_cosmetic_early"));
        assert!(rm_cosmetic.contains("__anvil_cosmetic"));
    }

    #[test]
    fn reader_closed_message_verifies_nonce_and_origin() {
        let nonce = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4";
        let valid = serde_json::json!({
            "type": "anvil_reader_closed",
            "nonce": nonce,
        })
        .to_string();
        assert!(parse_verified_reader_closed_message(
            &valid,
            nonce,
            "https://example.com/article",
            "https://example.com/article",
        ));
        assert!(parse_verified_reader_closed_message(
            &valid,
            nonce,
            "http://localhost:8080/post",
            "http://localhost:8080/post",
        ));
        // Wrong nonce rejected.
        assert!(!parse_verified_reader_closed_message(
            &valid,
            "00000000000000000000000000000000",
            "https://example.com/article",
            "https://example.com/article",
        ));
        // Cross-origin iframe rejected.
        assert!(!parse_verified_reader_closed_message(
            &valid,
            nonce,
            "https://example.com/article",
            "https://evil.example.net/frame",
        ));
        // Wrong type rejected.
        let wrong_type = serde_json::json!({
            "type": "anvil_pw_capture",
            "nonce": nonce,
        })
        .to_string();
        assert!(!parse_verified_reader_closed_message(
            &wrong_type,
            nonce,
            "https://example.com/article",
            "https://example.com/article",
        ));
    }

    #[test]
    fn webview_event_debug_redacts_password_capture_secret() {
        let secret = "SuperSecret!Pass#99";
        let ev = crate::platform::webview::WebViewEvent::PasswordCaptureCandidate {
            tab_id: 7,
            origin: "https://example.com".to_string(),
            url: "https://example.com/login".to_string(),
            username: "alice".to_string(),
            password: crate::platform::webview::SecretString::new(secret.to_string()),
        };
        let dbg = format!("{ev:?}");
        assert!(!dbg.contains(secret), "Debug output must not leak password: {dbg}");
        assert!(dbg.contains("[REDACTED]"), "Debug output must redact password: {dbg}");
    }
}
