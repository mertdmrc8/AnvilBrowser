use std::collections::HashSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::config::{AnimationSpeed, HOME_PAGE_URL};
use crate::storage::DEFAULT_BOOKMARK_GROUP;
use crate::theme::{all_themes, Color, ThemeId, ThemeTokens};

const MAX_BRIDGE_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_FIELD_CHARS: usize = 2048;
const MAX_REORDER_URLS: usize = 5000;
const MAX_FAVICON_DATA_URI_BUDGET_BYTES: usize = 700 * 1024;
const MAX_FAVICON_DIM: u32 = 32;

const MONOGRAM_COLORS: [&str; 6] = [
    "#2563EB", "#0F766E", "#7C3AED", "#B45309", "#DC2626", "#047857",
];

#[derive(Debug, Clone, Copy)]
pub struct HomeRenderOptions {
    pub animation_speed: AnimationSpeed,
    pub game_mode: bool,
    pub hidden_top_sites_count: usize,
    pub recoverable_tab_count: usize,
    pub onboarding_completed: bool,
    pub is_default_browser: bool,
}

impl Default for HomeRenderOptions {
    fn default() -> Self {
        Self {
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
            hidden_top_sites_count: 0,
            recoverable_tab_count: 0,
            onboarding_completed: true,
            is_default_browser: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeTopSite {
    pub title: String,
    pub url: String,
    pub favicon_data_uri: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeBookmarkCard {
    pub url: String,
    pub title: String,
    pub domain: String,
    pub group_name: String,
    pub favicon_data_uri: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HomeBridgeMessage {
    Search {
        query: String,
    },
    Navigate {
        url: String,
    },
    OpenNewTab {
        url: String,
    },
    AddBookmark {
        url: String,
        title: String,
        group_name: String,
    },
    EditBookmark {
        old_url: String,
        url: String,
        title: String,
        group_name: String,
    },
    RemoveBookmark {
        url: String,
    },
    MoveBookmarkGroup {
        url: String,
        group_name: String,
        #[serde(default)]
        no_reload: bool,
    },
    ReorderBookmarks {
        ordered_urls: Vec<String>,
    },
    RenameBookmarkGroup {
        old_name: String,
        new_name: String,
    },
    DeleteBookmarkGroup {
        name: String,
    },
    RemoveTopSite {
        url: String,
    },
    UnhideTopSite {
        url: String,
    },
    RestoreHiddenTopSites,
    ReorderTopSites {
        ordered_urls: Vec<String>,
    },
    OpenSettings,
    RestoreUncleanSession,
    DismissUncleanSession,
    DismissOnboarding,
    ImportChromeAll,
    SetTheme {
        theme_id: ThemeId,
    },
    OpenDefaultAppsSettings,
}

pub fn downscale_favicon_to_data_uri(png_bytes: &[u8]) -> Option<String> {
    if png_bytes.is_empty() || png_bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);

    let mut reader = image::ImageReader::new(std::io::Cursor::new(png_bytes));
    reader.set_format(image::ImageFormat::Png);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }

    let final_img = if img.width() > MAX_FAVICON_DIM || img.height() > MAX_FAVICON_DIM {
        img.resize(
            MAX_FAVICON_DIM,
            MAX_FAVICON_DIM,
            image::imageops::FilterType::CatmullRom,
        )
    } else {
        img
    };

    let mut encoded = Vec::new();
    final_img
        .write_to(&mut std::io::Cursor::new(&mut encoded), image::ImageFormat::Png)
        .ok()?;
    if encoded.is_empty() || encoded.len() > 32 * 1024 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", encode_base64(&encoded)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

pub fn parse_home_message(raw_json: &str) -> Option<HomeBridgeMessage> {
    if raw_json.len() > MAX_BRIDGE_MESSAGE_BYTES {
        return None;
    }
    let msg: HomeBridgeMessage = serde_json::from_str(raw_json).ok()?;
    match msg {
        HomeBridgeMessage::Search { query } => {
            let query = clean_text(&query)?;
            Some(HomeBridgeMessage::Search { query })
        }
        HomeBridgeMessage::Navigate { url } => {
            let url = validate_navigation_url(&url)?;
            Some(HomeBridgeMessage::Navigate { url })
        }
        HomeBridgeMessage::OpenNewTab { url } => {
            let url = validate_navigation_url(&url)?;
            Some(HomeBridgeMessage::OpenNewTab { url })
        }
        HomeBridgeMessage::AddBookmark {
            url,
            title,
            group_name,
        } => {
            let url = validate_http_url(&url)?;
            let title = clean_text(&title).unwrap_or_else(|| {
                url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| url.clone())
            });
            let group_name = clean_group(&group_name);
            Some(HomeBridgeMessage::AddBookmark {
                url,
                title,
                group_name,
            })
        }
        HomeBridgeMessage::EditBookmark {
            old_url,
            url,
            title,
            group_name,
        } => {
            let old_url = validate_http_url(&old_url)?;
            let url = validate_http_url(&url)?;
            let title = clean_text(&title).unwrap_or_else(|| {
                url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| url.clone())
            });
            let group_name = clean_group(&group_name);
            Some(HomeBridgeMessage::EditBookmark {
                old_url,
                url,
                title,
                group_name,
            })
        }
        HomeBridgeMessage::RemoveBookmark { url } => {
            let url = validate_http_url(&url)?;
            Some(HomeBridgeMessage::RemoveBookmark { url })
        }
        HomeBridgeMessage::MoveBookmarkGroup {
            url,
            group_name,
            no_reload,
        } => {
            let url = validate_http_url(&url)?;
            let group_name = clean_group(&group_name);
            Some(HomeBridgeMessage::MoveBookmarkGroup {
                url,
                group_name,
                no_reload,
            })
        }
        HomeBridgeMessage::ReorderBookmarks { ordered_urls } => {
            let clean = validate_reorder_urls(ordered_urls)?;
            Some(HomeBridgeMessage::ReorderBookmarks {
                ordered_urls: clean,
            })
        }
        HomeBridgeMessage::RenameBookmarkGroup { old_name, new_name } => {
            let old_clean = clean_group_strict(&old_name)?;
            let new_clean = clean_group_strict(&new_name)?;
            if old_clean == DEFAULT_BOOKMARK_GROUP || old_clean == new_clean {
                return None;
            }
            Some(HomeBridgeMessage::RenameBookmarkGroup {
                old_name: old_clean,
                new_name: new_clean,
            })
        }
        HomeBridgeMessage::DeleteBookmarkGroup { name } => {
            let clean = clean_group_strict(&name)?;
            if clean == DEFAULT_BOOKMARK_GROUP {
                return None;
            }
            Some(HomeBridgeMessage::DeleteBookmarkGroup { name: clean })
        }
        HomeBridgeMessage::RemoveTopSite { url } => {
            let url = validate_http_url(&url)?;
            Some(HomeBridgeMessage::RemoveTopSite { url })
        }
        HomeBridgeMessage::UnhideTopSite { url } => {
            let url = validate_http_url(&url)?;
            Some(HomeBridgeMessage::UnhideTopSite { url })
        }
        HomeBridgeMessage::RestoreHiddenTopSites => Some(HomeBridgeMessage::RestoreHiddenTopSites),
        HomeBridgeMessage::ReorderTopSites { ordered_urls } => {
            let clean = validate_reorder_urls(ordered_urls)?;
            Some(HomeBridgeMessage::ReorderTopSites {
                ordered_urls: clean,
            })
        }
        HomeBridgeMessage::OpenSettings => Some(HomeBridgeMessage::OpenSettings),
        HomeBridgeMessage::RestoreUncleanSession => Some(HomeBridgeMessage::RestoreUncleanSession),
        HomeBridgeMessage::DismissUncleanSession => Some(HomeBridgeMessage::DismissUncleanSession),
        HomeBridgeMessage::DismissOnboarding => Some(HomeBridgeMessage::DismissOnboarding),
        HomeBridgeMessage::ImportChromeAll => Some(HomeBridgeMessage::ImportChromeAll),
        HomeBridgeMessage::SetTheme { theme_id } => Some(HomeBridgeMessage::SetTheme { theme_id }),
        HomeBridgeMessage::OpenDefaultAppsSettings => {
            Some(HomeBridgeMessage::OpenDefaultAppsSettings)
        }
    }
}

pub fn render_home_html(
    theme: &ThemeTokens,
    search_engine_name: &str,
    bookmarks: &[HomeBookmarkCard],
    groups: &[String],
    is_private: bool,
) -> String {
    render_home_html_with_top_sites(
        theme,
        search_engine_name,
        bookmarks,
        groups,
        &[],
        is_private,
    )
}

pub fn render_home_html_with_top_sites(
    theme: &ThemeTokens,
    search_engine_name: &str,
    bookmarks: &[HomeBookmarkCard],
    groups: &[String],
    top_sites: &[HomeTopSite],
    is_private: bool,
) -> String {
    render_home_html_full(
        theme,
        search_engine_name,
        bookmarks,
        groups,
        top_sites,
        is_private,
        None,
    )
}

pub fn render_home_html_full(
    theme: &ThemeTokens,
    search_engine_name: &str,
    bookmarks: &[HomeBookmarkCard],
    groups: &[String],
    top_sites: &[HomeTopSite],
    is_private: bool,
    initial_error: Option<&str>,
) -> String {
    render_home_html_with_options(
        theme,
        search_engine_name,
        bookmarks,
        groups,
        top_sites,
        is_private,
        initial_error,
        AnimationSpeed::Normal,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_home_html_with_options(
    theme: &ThemeTokens,
    search_engine_name: &str,
    bookmarks: &[HomeBookmarkCard],
    groups: &[String],
    top_sites: &[HomeTopSite],
    is_private: bool,
    initial_error: Option<&str>,
    animation_speed: AnimationSpeed,
) -> String {
    render_home_html_ex(
        theme,
        search_engine_name,
        bookmarks,
        groups,
        top_sites,
        is_private,
        initial_error,
        HomeRenderOptions {
            animation_speed,
            game_mode: false,
            hidden_top_sites_count: 0,
            ..HomeRenderOptions::default()
        },
    )
}

#[derive(Debug, Clone, Serialize)]
struct HomeSuggestion {
    title: String,
    url: String,
    domain: String,
}

#[allow(clippy::too_many_arguments)]
pub fn render_home_html_ex(
    theme: &ThemeTokens,
    search_engine_name: &str,
    bookmarks: &[HomeBookmarkCard],
    groups: &[String],
    top_sites: &[HomeTopSite],
    is_private: bool,
    initial_error: Option<&str>,
    opts: HomeRenderOptions,
) -> String {
    let effective_anim = if opts.game_mode {
        AnimationSpeed::Off
    } else {
        opts.animation_speed
    };
    let anim_scale = effective_anim.duration_scale();
    let is_anim_off = effective_anim == AnimationSpeed::Off;
    let color_scheme = if theme.is_dark { "dark" } else { "light" };
    let bg_base = theme_base_bg_hex(theme);
    let bg_css = color_to_css(theme.bg);
    let surface_css = color_to_css(theme.surface);
    let fg_css = color_to_css(theme.fg);
    let muted_fg_css = color_to_css(theme.muted_fg);
    let border_css = color_to_css(theme.border);
    let input_bg_css = color_to_css(theme.input_bg);
    let pop_bg_css = color_to_css(theme.pop_bg);
    let pop_border_css = color_to_css(theme.pop_border);
    let accent_css = color_to_css(theme.accent);
    let accent_fg_css = color_to_css(theme.accent_fg());
    let accent_soft_css = color_to_css(theme.accent_soft);
    let accent_border_css = color_to_css(theme.accent_border);
    let spec_top_css = color_to_css(theme.specular_top());
    let glow_a_css = color_to_css(theme.ambient_glow());
    let glow_b_css = color_to_css(theme.secondary_glow());
    let hover_css = color_to_css(theme.hover);
    let is_swiss = theme.is_swiss();
    let body_classes = build_page_body_class(theme.id, is_anim_off, opts.game_mode);
    let body_class = format!(r#" class="{body_classes}""#);
    let theme_signature_css = render_theme_signature_css(theme.id);
    let card_shadow = if is_swiss {
        "none"
    } else if theme.is_dark {
        "0 8px 24px rgba(0, 0, 0, 0.24)"
    } else {
        "0 6px 20px rgba(45, 24, 30, 0.07)"
    };
    let card_shadow_hover = if is_swiss {
        "none"
    } else if theme.is_dark {
        "0 14px 32px rgba(0, 0, 0, 0.36)"
    } else {
        "0 10px 26px rgba(45, 24, 30, 0.12)"
    };
    let sheen_top = if is_swiss {
        "transparent"
    } else if theme.is_dark {
        "rgba(255, 224, 198, 0.07)"
    } else {
        "rgba(255, 255, 255, 0.72)"
    };
    let backdrop_opacity = if is_swiss {
        "0"
    } else if theme.is_dark {
        "0.90"
    } else {
        "0.78"
    };
    let glass_filter = if is_swiss {
        "none"
    } else {
        "blur(24px) saturate(160%)"
    };
    let glass_filter_sm = if is_swiss {
        "none"
    } else {
        "blur(18px) saturate(150%)"
    };
    let spec_shadow = if is_swiss {
        "none"
    } else {
        "inset 0 1px 0 var(--spec-top)"
    };
    let hover_border = if is_swiss {
        "var(--accent)"
    } else {
        "var(--accent-border)"
    };
    let url_radius = theme.url_radius.max(0.0);
    let ctrl_radius = theme.ctrl_radius.max(0.0);
    let card_radius = if is_swiss {
        ctrl_radius
    } else {
        theme.canvas_radius.clamp(12.0, 18.0)
    };
    let empty_radius = if is_swiss {
        ctrl_radius
    } else {
        theme.canvas_radius.clamp(14.0, 18.0)
    };

    let safe_cards: Vec<&HomeBookmarkCard> = bookmarks
        .iter()
        .filter(|card| validate_http_url(&card.url).is_some())
        .collect();
    let safe_top_sites: Vec<&HomeTopSite> = top_sites
        .iter()
        .filter(|site| validate_http_url(&site.url).is_some())
        .take(12)
        .collect();
    let effective_groups = collect_groups(groups, bookmarks);
    let groups_json = json_for_script_tag(&effective_groups);
    let mut seen_suggestions = HashSet::new();
    let mut suggestions: Vec<HomeSuggestion> = Vec::new();
    for card in &safe_cards {
        let u = card.url.trim();
        if seen_suggestions.insert(u.to_string()) {
            suggestions.push(HomeSuggestion {
                title: display_title(card).to_string(),
                url: u.to_string(),
                domain: display_domain(card).to_string(),
            });
        }
    }
    for site in &safe_top_sites {
        let u = site.url.trim();
        if seen_suggestions.insert(u.to_string()) {
            let domain = url::Url::parse(u)
                .ok()
                .and_then(|parsed| parsed.host_str().map(str::to_string))
                .unwrap_or_else(|| u.to_string());
            let title = if site.title.trim().is_empty() {
                domain.clone()
            } else {
                site.title.trim().to_string()
            };
            suggestions.push(HomeSuggestion {
                title,
                url: u.to_string(),
                domain,
            });
        }
    }
    let suggestions_json = json_for_script_tag(&suggestions);
    let esc_engine = escape_html(search_engine_name);

    let drag_shadow = if is_swiss {
        "0 0 0 1px var(--accent)"
    } else {
        "0 18px 40px rgba(0, 0, 0, 0.34), 0 0 0 1px var(--accent)"
    };
    let (danger_fg, danger_border) = theme_danger_colors(theme);
    let mut html = String::with_capacity(24 * 1024);
    let _ = write!(
        html,
        r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none';">
<title>AnvilBrowser — Anasayfa</title>
<style>
:root{{color-scheme:{color_scheme};--anim-scale:{anim_scale:.2};--bg:{bg_css};--bg-base:{bg_base};--surface:{surface_css};--fg:{fg_css};--muted:{muted_fg_css};--border:{border_css};--input-bg:{input_bg_css};--pop-bg:{pop_bg_css};--pop-border:{pop_border_css};--hover:{hover_css};--hover-border:{hover_border};--accent:{accent_css};--accent-fg:{accent_fg_css};--accent-soft:{accent_soft_css};--accent-border:{accent_border_css};--danger-fg:{danger_fg};--danger-border:{danger_border};--spec-top:{spec_top_css};--glow-a:{glow_a_css};--glow-b:{glow_b_css};--sheen:{sheen_top};--glass:{glass_filter};--glass-sm:{glass_filter_sm};--spec-shadow:{spec_shadow};--shadow:{card_shadow};--shadow-hover:{card_shadow_hover};--drag-shadow:{drag_shadow};--backdrop-op:{backdrop_opacity};--url-r:{url_radius}px;--ctrl-r:{ctrl_radius}px;--card-r:{card_radius}px;--empty-r:{empty_radius}px;}}
*{{box-sizing:border-box;margin:0;padding:0;}}
::-webkit-scrollbar{{width:8px;height:8px;}}
::-webkit-scrollbar-track{{background:transparent;}}
::-webkit-scrollbar-thumb{{background:var(--border);border-radius:999px;border:2px solid transparent;background-clip:content-box;}}
::-webkit-scrollbar-thumb:hover{{background:var(--accent-border);border:2px solid transparent;background-clip:content-box;}}
html{{height:100%;background:var(--bg-base);}}
body{{min-height:100vh;width:100%;background:transparent;position:relative;color:var(--fg);font-family:"Segoe UI Variable","Segoe UI",system-ui,-apple-system,sans-serif;-webkit-font-smoothing:antialiased;overflow-x:hidden;}}
body.anim-off *,body.anim-off *::before,body.anim-off *::after{{animation-duration:.01ms!important;animation-delay:0ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}
body.game-mode *,body.game-mode *::before,body.game-mode *::after{{backdrop-filter:none!important;-webkit-backdrop-filter:none!important;}}
.sr-only{{position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip:rect(0,0,0,0);white-space:nowrap;border:0;}}
.backdrop{{position:fixed;inset:0;pointer-events:none;z-index:0;background:radial-gradient(960px 460px at 50% -140px,var(--glow-a),transparent 72%),radial-gradient(760px 420px at 88% 10%,var(--glow-b),transparent 74%),radial-gradient(640px 360px at 10% 88%,var(--glow-b),transparent 76%);opacity:var(--backdrop-op);}}
@keyframes anvilFadeUp{{from{{opacity:0;transform:translateY(10px);}}to{{opacity:1;transform:translateY(0);}}}}
@keyframes anvilSlideDown{{from{{opacity:0;transform:translateY(-10px);}}to{{opacity:1;transform:translateY(0);}}}}
@keyframes anvilTileIn{{from{{opacity:0;transform:translateY(14px) scale(.93);}}to{{opacity:1;transform:translateY(0) scale(1);}}}}
@keyframes anvilPanelDrop{{from{{opacity:0;transform:translateY(-8px) scale(.98);}}to{{opacity:1;transform:translateY(0) scale(1);}}}}
button,input,select{{font:inherit;color:inherit;}}
select option,select optgroup{{background-color:var(--bg-base);color:var(--fg);}}
.page{{position:relative;z-index:1;max-width:960px;margin:0 auto;padding:28px 32px 64px;display:flex;flex-direction:column;gap:28px;}}
.topbar{{display:flex;align-items:center;justify-content:space-between;gap:16px;flex-wrap:wrap;animation:anvilSlideDown calc(280ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.brand{{display:flex;align-items:center;gap:11px;font-weight:600;font-size:15px;letter-spacing:-0.015em;}}
.logo{{width:32px;height:32px;border-radius:999px;display:grid;place-items:center;flex:none;transition:transform calc(260ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.brand:hover .logo{{transform:scale(1.08) rotate(-4deg);}}
.badge{{font-size:11px;font-weight:600;padding:3px 9px;border-radius:999px;background:var(--accent-soft);border:1px solid var(--accent-border);box-shadow:var(--spec-shadow);color:var(--fg);}}
.top-right{{display:flex;align-items:center;gap:14px;}}
.clock-wrap{{text-align:right;line-height:1.25;}}
.greeting{{font-size:12px;color:var(--muted);}}
.clock{{font-size:16px;font-weight:600;font-variant-numeric:tabular-nums;letter-spacing:0.01em;}}
.btn{{display:inline-flex;align-items:center;justify-content:center;gap:7px;padding:7px 13px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent),var(--surface);backdrop-filter:var(--glass-sm);-webkit-backdrop-filter:var(--glass-sm);box-shadow:var(--spec-shadow);color:var(--fg);font-size:12.5px;font-weight:500;cursor:pointer;transition:border-color calc(160ms * var(--anim-scale)) ease,background calc(160ms * var(--anim-scale)) ease,box-shadow calc(160ms * var(--anim-scale)) ease,transform calc(170ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.btn:hover,.btn:focus-visible{{border-color:var(--hover-border);background:linear-gradient(180deg,var(--sheen),transparent),var(--hover);box-shadow:var(--spec-shadow);transform:translateY(-1px);}}
.btn:active{{transform:scale(.96);}}
.btn-accent{{background:linear-gradient(180deg,var(--sheen),transparent),var(--accent-soft);border-color:var(--accent-border);}}
.btn-accent:hover,.btn-accent:focus-visible{{border-color:var(--accent);background:var(--accent-soft);}}
.btn-primary{{background:var(--accent);border-color:var(--accent);color:var(--accent-fg);box-shadow:var(--spec-shadow);font-weight:600;padding:8px 16px;}}
.btn-primary:hover,.btn-primary:focus-visible{{filter:brightness(0.94);border-color:var(--accent);background:var(--accent);}}
.btn-sm{{padding:4px 9px;font-size:11px;}}
.btn:focus-visible,.pill:focus-visible,.group-hdr:focus-visible,.card-link:focus-visible,.top-tile-link:focus-visible,.act-btn:focus-visible,.top-tile-rm:focus-visible,.grp-act-btn:focus-visible{{outline:2px solid var(--accent);outline-offset:2px;}}
.home-err{{color:var(--danger-fg);border:1px solid var(--danger-border);background:rgba(239,68,68,.10);padding:10px 14px;border-radius:var(--ctrl-r);margin-bottom:14px;font-size:12.5px;line-height:1.4;}}
.home-err[hidden]{{display:none;}}
.undo-banner{{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:9px 14px;border-radius:var(--ctrl-r);border:1px solid var(--accent-border);background:var(--accent-soft);font-size:12.5px;}}
.undo-banner[hidden]{{display:none;}}
.recovery-banner{{display:flex;align-items:center;justify-content:space-between;gap:14px;flex-wrap:wrap;padding:12px 16px;border-radius:var(--card-r);border:1px solid var(--accent-border);background:linear-gradient(180deg,var(--sheen),transparent 65%),var(--accent-soft);backdrop-filter:var(--glass-sm);-webkit-backdrop-filter:var(--glass-sm);box-shadow:var(--spec-shadow),var(--shadow);animation:anvilSlideDown calc(240ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.recovery-banner[hidden]{{display:none;}}
.recovery-left{{display:flex;align-items:center;gap:10px;min-width:0;flex:1;font-size:13px;font-weight:500;}}
.recovery-ico{{width:28px;height:28px;border-radius:var(--ctrl-r);display:grid;place-items:center;background:var(--surface);border:1px solid var(--accent-border);color:var(--accent);flex:none;}}
.recovery-actions{{display:flex;align-items:center;gap:8px;flex-wrap:wrap;}}
.welcome-card{{padding:18px 20px;border-radius:var(--card-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent 55%),var(--surface);backdrop-filter:var(--glass);-webkit-backdrop-filter:var(--glass);box-shadow:var(--spec-shadow),var(--shadow);display:flex;flex-direction:column;gap:14px;animation:anvilFadeUp calc(280ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.welcome-card[hidden]{{display:none;}}
.welcome-head{{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;}}
.welcome-title{{font-size:15px;font-weight:600;letter-spacing:-0.015em;}}
.welcome-sub{{font-size:12px;color:var(--muted);margin-top:2px;}}
.welcome-grid{{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px;}}
.welcome-step{{padding:14px;border-radius:var(--card-r);border:1px solid var(--border);background:var(--input-bg);display:flex;flex-direction:column;gap:10px;justify-content:space-between;}}
.welcome-step-top{{display:flex;align-items:center;gap:8px;}}
.welcome-num{{width:22px;height:22px;border-radius:999px;background:var(--accent-soft);border:1px solid var(--accent-border);color:var(--fg);font-size:11px;font-weight:700;display:grid;place-items:center;flex:none;}}
.welcome-step-title{{font-size:13px;font-weight:600;}}
.welcome-step-desc{{font-size:11.5px;color:var(--muted);line-height:1.4;}}
.welcome-swatches{{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:6px;}}
.welcome-swatch{{display:flex;flex-direction:column;align-items:center;gap:4px;padding:6px 4px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);cursor:pointer;font-size:10px;color:var(--fg);transition:border-color calc(140ms * var(--anim-scale)) ease,transform calc(160ms * var(--anim-scale)) ease;}}
.welcome-swatch:hover,.welcome-swatch:focus-visible{{border-color:var(--accent);transform:translateY(-1px);outline:none;}}
.welcome-swatch.active{{border-color:var(--accent);box-shadow:0 0 0 1px var(--accent);background:var(--accent-soft);}}
.welcome-dot{{width:22px;height:14px;border-radius:4px;border:1px solid var(--border);display:inline-flex;overflow:hidden;}}
.welcome-dot span{{flex:1;height:100%;display:block;}}
.welcome-swatch-lbl{{max-width:100%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-weight:500;}}
@media(max-width:820px){{.welcome-grid{{grid-template-columns:1fr;}}}}
.hero{{position:relative;z-index:20;display:flex;flex-direction:column;align-items:center;gap:10px;padding:40px 0 18px;animation:anvilFadeUp calc(320ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) calc(45ms * var(--anim-scale)) backwards;}}
.search-wrap{{width:100%;max-width:640px;position:relative;z-index:20;}}
.search-form{{width:100%;position:relative;display:flex;align-items:center;}}
.search-ico{{position:absolute;left:20px;color:var(--muted);pointer-events:none;display:grid;place-items:center;z-index:2;transition:color calc(180ms * var(--anim-scale)) ease;}}
.search-form:focus-within .search-ico{{color:var(--accent);}}
.search-input{{width:100%;padding:15px 124px 15px 50px;border-radius:var(--url-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent 58%),var(--input-bg);backdrop-filter:var(--glass);-webkit-backdrop-filter:var(--glass);box-shadow:var(--spec-shadow),var(--shadow);color:var(--fg);font-size:15px;outline:none;transition:border-color calc(180ms * var(--anim-scale)) ease,box-shadow calc(200ms * var(--anim-scale)) ease,transform calc(200ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.search-input::placeholder{{color:var(--muted);}}
.search-input:focus{{border-color:var(--accent);box-shadow:var(--spec-shadow),0 0 0 2px var(--accent-soft),var(--shadow-hover);transform:scale(1.012);}}
.engine-chip{{position:absolute;right:12px;padding:4px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);color:var(--muted);font-size:11.5px;font-weight:500;pointer-events:none;max-width:104px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;z-index:2;}}
.home-suggest{{position:absolute;top:calc(100% + 6px);left:0;right:0;z-index:30;border-radius:var(--card-r);border:1px solid var(--pop-border);background:var(--pop-bg);backdrop-filter:var(--glass);-webkit-backdrop-filter:var(--glass);box-shadow:var(--spec-shadow),var(--shadow-hover);padding:5px;display:flex;flex-direction:column;gap:2px;max-height:320px;overflow-y:auto;}}
.home-suggest[hidden]{{display:none;}}
.home-suggest-item{{display:flex;align-items:center;justify-content:space-between;gap:12px;width:100%;padding:8px 11px;border-radius:var(--ctrl-r);border:1px solid transparent;background:transparent;color:var(--fg);text-align:left;cursor:pointer;transition:background calc(120ms * var(--anim-scale)) ease,border-color calc(120ms * var(--anim-scale)) ease;}}
.home-suggest-item:hover,.home-suggest-item.active{{background:var(--accent-soft);border-color:var(--accent-border);}}
.home-suggest-title{{font-size:13px;font-weight:600;color:var(--fg);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:0;flex:1;}}
.home-suggest-url{{font-size:11.5px;color:var(--muted);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:48%;flex:none;}}
.search-hints{{font-size:11px;color:var(--muted);letter-spacing:0.01em;}}
.search-hints code{{font-family:"JetBrains Mono","Consolas",monospace;font-size:10.5px;padding:1px 4px;border-radius:3px;border:1px solid var(--border);background:var(--surface);color:var(--fg);}}
.private-hint{{font-size:12px;color:var(--muted);}}
.top-sites{{display:flex;flex-direction:column;gap:12px;}}
.top-sites-head{{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;}}
.top-sites-grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(108px,1fr));gap:10px;}}
.top-tile{{position:relative;border-radius:var(--card-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent 58%),var(--surface);box-shadow:var(--spec-shadow),var(--shadow);animation:anvilTileIn calc(340ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) calc(var(--i,0) * 28ms * var(--anim-scale)) backwards;transition:border-color calc(170ms * var(--anim-scale)) ease,background calc(170ms * var(--anim-scale)) ease,box-shadow calc(190ms * var(--anim-scale)) ease,transform calc(210ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),opacity calc(185ms * var(--anim-scale)) ease;}}
.top-tile:hover,.top-tile:focus-within{{transform:translateY(-3px);border-color:var(--hover-border);background:linear-gradient(180deg,var(--sheen),transparent 62%),var(--hover);box-shadow:var(--spec-shadow),var(--shadow-hover);}}
.top-tile:active{{transform:scale(.965);}}
.top-tile-link{{display:flex;flex-direction:column;align-items:center;text-align:center;gap:7px;padding:14px 8px 12px;border-radius:var(--card-r);text-decoration:none;color:inherit;width:100%;min-width:0;user-select:none;-webkit-user-select:none;}}
.top-tile-title{{font-size:11.5px;font-weight:500;max-width:100%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;color:var(--fg);}}
.top-tile-rm{{position:absolute;top:5px;right:5px;width:20px;height:20px;border-radius:999px;border:1px solid var(--border);background:var(--input-bg);color:var(--fg);display:grid;place-items:center;cursor:pointer;opacity:0;pointer-events:none;transform:translateY(-3px) scale(.92);transition:opacity calc(150ms * var(--anim-scale)) ease,border-color calc(140ms * var(--anim-scale)) ease,color calc(140ms * var(--anim-scale)) ease,background calc(140ms * var(--anim-scale)) ease,transform calc(180ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);z-index:2;}}
.top-tile:hover .top-tile-rm,.top-tile:focus-within .top-tile-rm{{opacity:1;pointer-events:auto;transform:translateY(0) scale(1);}}
.top-tile-rm:hover,.top-tile-rm:focus-visible{{border-color:var(--danger-fg);background:var(--input-bg);color:var(--danger-fg);transform:scale(1.08);}}
.section-head{{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;margin-bottom:16px;animation:anvilFadeUp calc(280ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) calc(80ms * var(--anim-scale)) backwards;}}
.section-title{{font-size:15px;font-weight:600;color:var(--fg);letter-spacing:-0.015em;}}
.pills{{display:flex;align-items:center;gap:6px;flex-wrap:wrap;flex:1;justify-content:center;}}
.pill{{padding:5px 12px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent),var(--surface);backdrop-filter:var(--glass-sm);-webkit-backdrop-filter:var(--glass-sm);box-shadow:var(--spec-shadow);color:var(--muted);font-size:12px;font-weight:500;cursor:pointer;transition:color calc(150ms * var(--anim-scale)) ease,border-color calc(150ms * var(--anim-scale)) ease,background calc(150ms * var(--anim-scale)) ease,transform calc(170ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.pill:hover,.pill.active{{color:var(--fg);border-color:var(--hover-border);background:linear-gradient(180deg,var(--sheen),transparent),var(--accent-soft);}}
.pill:hover{{transform:translateY(-1px);}}
.pill:active{{transform:scale(.95);}}
.add-form{{margin-bottom:18px;padding:16px;border-radius:var(--card-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent 52%),var(--surface);backdrop-filter:var(--glass);-webkit-backdrop-filter:var(--glass);box-shadow:var(--spec-shadow),var(--shadow);display:grid;grid-template-columns:1.2fr 1fr 1fr auto;gap:10px;align-items:end;animation:anvilPanelDrop calc(220ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.add-form[hidden]{{display:none;}}
.field{{display:flex;flex-direction:column;gap:4px;}}
.field label{{font-size:11.5px;color:var(--muted);font-weight:500;}}
.field input,.field select{{width:100%;padding:8px 11px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);box-shadow:var(--spec-shadow);font-size:12.5px;outline:none;transition:border-color calc(150ms * var(--anim-scale)) ease,box-shadow calc(150ms * var(--anim-scale)) ease;}}
.field input:focus,.field select:focus{{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);}}
.form-actions{{display:flex;gap:6px;}}
.groups{{display:flex;flex-direction:column;gap:22px;}}
.group-section[hidden]{{display:none;}}
.group-section.drag-over{{outline:2px solid var(--accent);outline-offset:4px;border-radius:var(--card-r);}}
.group-section.collapsed .grid{{display:none;}}
.group-section.collapsed .group-chev{{transform:rotate(-90deg);}}
.group-hdr-bar{{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:11px;}}
.group-hdr{{display:flex;align-items:center;gap:8px;font-size:13px;font-weight:600;color:var(--fg);cursor:pointer;user-select:none;width:fit-content;padding:2px 6px 2px 2px;border-radius:var(--ctrl-r);transition:background calc(140ms * var(--anim-scale)) ease;}}
.group-hdr:hover{{background:var(--hover);}}
.group-actions{{display:inline-flex;align-items:center;gap:4px;opacity:0;pointer-events:none;transition:opacity calc(150ms * var(--anim-scale)) ease;}}
.group-hdr-bar:hover .group-actions,.group-hdr-bar:focus-within .group-actions{{opacity:1;pointer-events:auto;}}
.grp-act-btn{{padding:2px 7px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);color:var(--muted);font-size:11px;cursor:pointer;transition:border-color calc(140ms * var(--anim-scale)) ease,color calc(140ms * var(--anim-scale)) ease,background calc(140ms * var(--anim-scale)) ease;}}
.grp-act-btn:hover,.grp-act-btn:focus-visible{{border-color:var(--hover-border);color:var(--fg);background:var(--hover);}}
.grp-act-btn[data-grp-act="delete"]:hover,.grp-act-btn[data-grp-act="delete"]:focus-visible{{border-color:var(--danger-fg);color:var(--danger-fg);}}
.grp-rename-box{{display:inline-flex;align-items:center;gap:6px;flex-wrap:wrap;}}
.grp-rename-box input{{padding:4px 8px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12px;outline:none;}}
.grp-rename-box input:focus{{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);}}
.group-chev{{width:14px;height:14px;color:var(--muted);transition:transform calc(180ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1);flex:none;}}
.group-count{{font-size:11px;color:var(--muted);padding:2px 8px;border-radius:999px;border:1px solid var(--border);background:var(--surface);}}
.grid{{display:grid;grid-template-columns:repeat(auto-fill,minmax(118px,1fr));gap:10px;}}
.card{{position:relative;border-radius:var(--card-r);border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent 54%),var(--surface);box-shadow:var(--spec-shadow),var(--shadow);animation:anvilTileIn calc(340ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) calc(var(--i,0) * 28ms * var(--anim-scale)) backwards;transition:border-color calc(170ms * var(--anim-scale)) ease,background calc(170ms * var(--anim-scale)) ease,transform calc(210ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),box-shadow calc(190ms * var(--anim-scale)) ease,opacity calc(185ms * var(--anim-scale)) ease;}}
.card:hover,.card:focus-within{{transform:translateY(-3px);border-color:var(--hover-border);background:linear-gradient(180deg,var(--sheen),transparent 62%),var(--hover);box-shadow:var(--spec-shadow),var(--shadow-hover);}}
.card:not(:has(.edit-box,.move-box)):active{{transform:scale(.965);}}
.card:has(.edit-box,.move-box){{grid-column:span 2;z-index:4;}}
.drag-placeholder{{border-radius:var(--card-r);border:2px solid var(--accent-border);background:var(--accent-soft);opacity:.72;pointer-events:none;box-sizing:border-box;}}
.is-dragging-float{{position:fixed!important;z-index:1000!important;pointer-events:none!important;margin:0!important;will-change:transform;border-color:var(--accent)!important;box-shadow:var(--drag-shadow)!important;transition:none!important;animation:none!important;}}
.is-dragging-float .card-actions,.is-dragging-float .top-tile-rm{{opacity:0!important;pointer-events:none!important;}}
.is-removing{{pointer-events:none!important;opacity:0!important;transform:scale(.88)!important;animation:none!important;transition:opacity calc(185ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1),transform calc(185ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1)!important;}}
.top-tile.is-removing{{transform:scale(.82)!important;}}
body.anvil-dragging .card:not(.is-dragging-float):hover,body.anvil-dragging .card:not(.is-dragging-float):focus-within,body.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{{transform:none!important;}}
body.anvil-dragging .card:not(.is-dragging-float):hover .ico-box,body.anvil-dragging .card:not(.is-dragging-float):focus-within .ico-box,body.anvil-dragging .top-tile:not(.is-dragging-float):hover .ico-box,body.anvil-dragging .top-tile:not(.is-dragging-float):focus-within .ico-box{{transform:none!important;}}
body.anvil-dragging .card:not(.is-dragging-float):hover::before,body.anvil-dragging .card:not(.is-dragging-float):focus-within::before,body.anvil-dragging .card:not(.is-dragging-float):hover::after,body.anvil-dragging .card:not(.is-dragging-float):focus-within::after,body.anvil-dragging .top-tile:not(.is-dragging-float):hover::before,body.anvil-dragging .top-tile:not(.is-dragging-float):focus-within::before,body.anvil-dragging .top-tile:not(.is-dragging-float):hover::after,body.anvil-dragging .top-tile:not(.is-dragging-float):focus-within::after{{transition:none!important;}}
.card-top{{position:relative;}}
.card-link{{display:flex;flex-direction:column;align-items:center;text-align:center;gap:7px;padding:24px 10px 12px;text-decoration:none;color:inherit;width:100%;min-width:0;border-radius:var(--card-r);user-select:none;-webkit-user-select:none;}}
.ico-box{{width:40px;height:40px;border-radius:var(--ctrl-r);display:grid;place-items:center;flex:none;overflow:hidden;border:1px solid var(--border);background:linear-gradient(180deg,var(--sheen),transparent),var(--input-bg);box-shadow:var(--spec-shadow);transition:transform calc(220ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.card:hover .ico-box,.top-tile:hover .ico-box{{transform:translateY(-2px) scale(1.08);}}
.ico-box img{{width:22px;height:22px;object-fit:contain;display:block;}}
.mono{{width:100%;height:100%;display:grid;place-items:center;color:#fff;font-size:15px;font-weight:700;}}
.meta{{width:100%;min-width:0;text-align:center;}}
.title{{font-size:12px;font-weight:600;max-width:100%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;letter-spacing:-0.01em;}}
.domain{{font-size:10.5px;color:var(--muted);max-width:100%;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-top:2px;}}
.card-actions{{position:absolute;top:4px;right:4px;display:flex;gap:2px;opacity:0;pointer-events:none;transform:translateY(-3px) scale(.92);transition:opacity calc(150ms * var(--anim-scale)) ease,transform calc(180ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);z-index:2;}}
.card:hover .card-actions,.card:focus-within .card-actions{{opacity:1;pointer-events:auto;transform:translateY(0) scale(1);}}
.card:has(.edit-box,.move-box) .card-actions{{opacity:0!important;pointer-events:none!important;}}
.act-btn{{width:20px;height:20px;padding:0;display:grid;place-items:center;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);box-shadow:var(--spec-shadow);color:var(--fg);cursor:pointer;transition:border-color calc(140ms * var(--anim-scale)) ease,background calc(140ms * var(--anim-scale)) ease,color calc(140ms * var(--anim-scale)) ease,transform calc(140ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.act-btn:hover,.act-btn:focus-visible{{border-color:var(--hover-border);background:var(--accent-soft);transform:scale(1.08);}}
.act-btn[data-act="remove"]:hover,.act-btn[data-act="remove"]:focus-visible{{border-color:var(--danger-fg);color:var(--danger-fg);background:var(--input-bg);}}
.form-err{{grid-column:1/-1;font-size:11.5px;color:var(--danger-fg);margin-top:2px;}}
.form-err[hidden]{{display:none;}}
.move-box,.edit-box{{padding:8px 10px 10px;border-top:1px solid var(--border);display:flex;gap:6px;flex-wrap:wrap;align-items:center;animation:anvilPanelDrop calc(180ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.edit-box{{flex-direction:column;align-items:stretch;}}
.edit-box input,.edit-box select,.move-box select,.move-box input{{flex:1;min-width:95px;padding:5px 8px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:11.5px;outline:none;transition:border-color calc(150ms * var(--anim-scale)) ease,box-shadow calc(150ms * var(--anim-scale)) ease;}}
.edit-box input:focus,.edit-box select:focus,.move-box select:focus,.move-box input:focus{{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);}}
.edit-box input[hidden],.move-box input[hidden]{{display:none;}}
.edit-row{{display:flex;gap:6px;justify-content:flex-end;}}
.empty{{border:1px solid var(--border);border-radius:var(--empty-r);padding:44px 28px;text-align:center;background:linear-gradient(180deg,var(--sheen),transparent 58%),var(--surface);backdrop-filter:var(--glass);-webkit-backdrop-filter:var(--glass);box-shadow:var(--spec-shadow),var(--shadow);display:flex;flex-direction:column;align-items:center;gap:14px;animation:anvilFadeUp calc(320ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) calc(100ms * var(--anim-scale)) backwards;}}
.empty-ico{{width:48px;height:48px;border-radius:var(--card-r);display:grid;place-items:center;border:1px solid var(--border);background:var(--accent-soft);color:var(--accent);box-shadow:var(--spec-shadow);}}
.empty p{{font-size:13.5px;color:var(--muted);max-width:380px;line-height:1.5;}}
@media(hover:none),(pointer:coarse){{.card-actions,.top-tile-rm,.group-actions{{opacity:1;pointer-events:auto;transform:none;}}}}
@media(max-width:720px){{.page{{padding:22px 18px 48px;}}.hero{{padding:24px 0 10px;}}.add-form{{grid-template-columns:1fr;}}}}
@media(max-width:420px){{.card:has(.edit-box,.move-box){{grid-column:span 1;}}}}
@media(prefers-reduced-motion:reduce){{*,*::before,*::after{{animation-duration:.01ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}}}{theme_signature_css}
.card:has(.edit-box,.move-box),.card:has(.edit-box,.move-box):hover,.card:has(.edit-box,.move-box):focus-within,.card:has(.edit-box,.move-box):active{{transform:none!important;}}
</style>
</head>
<body{body_class}>
<div class="backdrop" aria-hidden="true"></div>
<div class="sr-only" id="homeLive" aria-live="polite" aria-atomic="true"></div>
<div class="page">
  <header class="topbar">
    <div class="brand">
      <div class="logo" aria-hidden="true">
        <svg width="32" height="32" viewBox="0 0 512 512" fill="none">
          <defs>
            <radialGradient id="ab_c" cx="45%" cy="38%" r="62%"><stop offset="0%" stop-color='#1A2238'/><stop offset="70%" stop-color='#0B0F1D'/><stop offset="100%" stop-color='#05070E'/></radialGradient>
            <linearGradient id="ab_f" x1="0%" y1="100%" x2="100%" y2="0%"><stop offset="0%" stop-color='#BE123C'/><stop offset="45%" stop-color='#F97316'/><stop offset="100%" stop-color='#FDE047'/></linearGradient>
            <linearGradient id="ab_i" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stop-color='#67E8F9'/><stop offset="48%" stop-color='#3B82F6'/><stop offset="100%" stop-color='#312E81'/></linearGradient>
            <linearGradient id="ab_r" x1="0%" y1="0%" x2="100%" y2="100%"><stop offset="0%" stop-color='#38BDF8'/><stop offset="100%" stop-color='#6366F1'/></linearGradient>
          </defs>
          <circle cx="256" cy="256" r="214" fill="url(#ab_c)"/>
          <path d="M74 176C110 66 236 12 350 56 454 96 504 214 468 320 446 382 396 426 336 450 402 398 432 308 406 224 378 136 296 88 206 104 148 114 102 142 74 176Z" fill="url(#ab_f)"/>
          <path d="M438 336C402 446 276 500 162 456 58 416 8 298 44 192 66 130 116 86 176 62 110 114 80 204 106 288 134 376 216 424 306 408 364 398 410 370 438 336Z" fill="url(#ab_i)"/>
          <polygon points="256,132 354,344 298,344 256,244" fill="url(#ab_r)"/>
          <polygon points="256,132 158,344 214,344 256,244" fill='#F8FAFC'/>
          <polygon points="196,294 316,294 334,332 178,332" fill="url(#ab_f)"/>
          <polygon points="256,240 278,280 256,268 234,280" fill='#FFFFFF'/>
        </svg>
      </div>
      <span>AnvilBrowser</span>
      {private_badge}
    </div>
    <div class="top-right">
      <div class="clock-wrap">
        <div class="greeting" id="greeting">İyi günler</div>
        <div class="clock" id="clock">--:--</div>
      </div>
      <button type="button" class="btn" id="settingsBtn">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="3"/>
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>
        </svg>
        <span>Ayarlar</span>
      </button>
    </div>
  </header>

  {recovery_banner_html}
  {welcome_card_html}
  <section class="hero">
    <div class="search-wrap" id="searchWrap">
      <form class="search-form" id="searchForm" autocomplete="off">
        <span class="search-ico" aria-hidden="true">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>
          </svg>
        </span>
        <input class="search-input" id="searchInput" type="text" autocomplete="off" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="homeSuggestList" placeholder="{esc_engine} ile ara veya URL yaz...">
        <span class="engine-chip" aria-hidden="true">{esc_engine}</span>
      </form>
      <div class="home-suggest" id="homeSuggestList" role="listbox" hidden></div>
    </div>
    <div class="search-hints" aria-label="Arama kısayolları">Kısayollar: <code>!g</code> Google · <code>!d</code> DuckDuckGo · <code>!y</code> Yandex · <code>!yt</code> YouTube · <code>!w</code> Vikipedi</div>
    {private_hint}
  </section>

  <section aria-label="Yer İmleri">
    <div class="section-head">
      <h2 class="section-title">Yer İmleri</h2>
      <div class="pills" id="groupPills">
        <button type="button" class="pill active" data-group="*">Tümü</button>
"#,
        private_badge = if is_private {
            r#"<span class="badge">Gizli Sekme</span>"#
        } else {
            ""
        },
        private_hint = if is_private {
            r#"<div class="private-hint">Geçmiş ve çerezler bu gizli sekmede kaydedilmez.</div>"#
        } else {
            ""
        },
        recovery_banner_html = if !is_private && opts.recoverable_tab_count > 0 {
            format!(
                r#"<section class="recovery-banner" id="recoveryBanner" role="status">
    <div class="recovery-left">
      <span class="recovery-ico" aria-hidden="true">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5"/></svg>
      </span>
      <span>Önceki oturum beklenmedik şekilde kapandı ({n} sekme)</span>
    </div>
    <div class="recovery-actions">
      <button type="button" class="btn btn-primary" id="restoreSessionBtn">Önceki Oturumu Geri Yükle</button>
      <button type="button" class="btn" id="dismissSessionBtn">Kapat</button>
    </div>
  </section>"#,
                n = opts.recoverable_tab_count
            )
        } else {
            String::new()
        },
        welcome_card_html = if !is_private && !opts.onboarding_completed {
            let mut swatches = String::new();
            for t in all_themes() {
                let tid = serde_json::to_value(t.id)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let active_cls = if t.id == theme.id { " active" } else { "" };
                let tbg = color_to_css(t.bg);
                let tacc = color_to_css(t.accent);
                let tname = escape_html(t.name);
                let _ = write!(
                    swatches,
                    r#"<button type="button" class="welcome-swatch{active_cls}" data-welcome-theme="{tid}" title="{tname}"><span class="welcome-dot"><span style="background:{tbg}"></span><span style="background:{tacc}"></span></span><span class="welcome-swatch-lbl">{tname}</span></button>"#
                );
            }
            let def_btn = if opts.is_default_browser {
                r#"<button type="button" class="btn" id="welcomeDefaultBtn" disabled>Varsayılan Tarayıcınız</button>"#
            } else {
                r#"<button type="button" class="btn btn-primary" id="welcomeDefaultBtn">Varsayılan Tarayıcı Yap</button>"#
            };
            format!(
                r#"<section class="welcome-card" id="welcomeCard" aria-label="Hızlı Kurulum">
    <div class="welcome-head">
      <div>
        <div class="welcome-title">AnvilBrowser'a Hoş Geldiniz</div>
        <div class="welcome-sub">Tarayıcınızı birkaç saniyede kendinize göre ayarlayın</div>
      </div>
      <button type="button" class="btn btn-sm" id="dismissOnboardingBtn">Kapat</button>
    </div>
    <div class="welcome-grid">
      <div class="welcome-step">
        <div>
          <div class="welcome-step-top"><span class="welcome-num">1</span><span class="welcome-step-title">Chrome / Firefox'tan Tek Tıkla Aktar</span></div>
          <p class="welcome-step-desc">Yer imlerinizi, ayarlarınızı ve şifrelerinizi mevcut tarayıcınızdan aktarın.</p>
        </div>
        <button type="button" class="btn btn-accent" id="welcomeImportBtn">Verileri Aktar</button>
      </div>
      <div class="welcome-step">
        <div>
          <div class="welcome-step-top"><span class="welcome-num">2</span><span class="welcome-step-title">8 Temadan Birini Seç</span></div>
          <p class="welcome-step-desc">Swiss Editorial ve Sunset Glass koleksiyonlarından tarzınızı seçin.</p>
        </div>
        <div class="welcome-swatches" id="welcomeThemeGrid">{swatches}</div>
      </div>
      <div class="welcome-step">
        <div>
          <div class="welcome-step-top"><span class="welcome-num">3</span><span class="welcome-step-title">Varsayılan Tarayıcı Yap</span></div>
          <p class="welcome-step-desc">Bağlantıların otomatik olarak AnvilBrowser'da açılması için Windows ayarlarını açın.</p>
        </div>
        {def_btn}
      </div>
    </div>
  </section>"#
            )
        } else {
            String::new()
        },
    );

    let populated_groups: HashSet<String> = safe_cards
        .iter()
        .map(|card| normalize_group(&card.group_name))
        .collect();
    for group in &effective_groups {
        if !populated_groups.contains(group) {
            continue;
        }
        let esc_group = escape_html(group);
        let _ = writeln!(
            html,
            r#"        <button type="button" class="pill" data-group="{esc_group}">{esc_group}</button>"#
        );
    }

    let home_err_html = match initial_error.map(str::trim).filter(|s| !s.is_empty()) {
        Some(err) => format!(
            r#"    <div class="home-err" id="homeErr" role="alert">{}</div>"#,
            escape_html(err)
        ),
        None => r#"    <div class="home-err" id="homeErr" role="alert" hidden></div>"#.to_string(),
    };
    let _ = writeln!(
        html,
        r#"      </div>
      <button type="button" class="btn btn-accent" id="toggleAddBtn">+ Yer İmi Ekle</button>
    </div>

{home_err_html}
    <form class="add-form" id="addForm" hidden>
      <div class="field">
        <label for="bmUrl">URL</label>
        <input id="bmUrl" type="text" placeholder="https://example.com veya github.com" required>
      </div>
      <div class="field">
        <label for="bmTitle">Başlık</label>
        <input id="bmTitle" type="text" placeholder="Örn: GitHub">
      </div>
      <div class="field">
        <label for="bmGroup">Grup</label>
        <select id="bmGroup">"#
    );

    for group in &effective_groups {
        let esc_group = escape_html(group);
        let _ = writeln!(
            html,
            r#"          <option value="{esc_group}">{esc_group}</option>"#
        );
    }
    html.push_str(
        r#"          <option value="__new__">+ Yeni grup...</option>
        </select>
        <input id="bmNewGroup" type="text" placeholder="Yeni grup adı" hidden>
      </div>
      <div class="form-actions">
        <button type="button" class="btn" id="cancelAddBtn">Vazgeç</button>
        <button type="submit" class="btn btn-accent">Ekle</button>
      </div>
      <div class="form-err" id="addFormErr" hidden></div>
    </form>
"#,
    );

    let mut favicon_budget_left: usize = MAX_FAVICON_DATA_URI_BUDGET_BYTES;

    if safe_cards.is_empty() {
        html.push_str(
            r#"    <div class="empty">
      <div class="empty-ico" aria-hidden="true">
        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/>
        </svg>
      </div>
      <p>Sık kullandığınız siteleri gruplayarak buraya sabitleyin.</p>
      <button type="button" class="btn btn-primary" id="emptyAddBtn">+ İlk Yer İmini Ekle</button>
    </div>
"#,
        );
    } else {
        html.push_str("    <div class=\"groups\" id=\"groupsWrap\">\n");
        let mut bm_anim_idx = 0usize;
        for group in &effective_groups {
            let group_cards: Vec<&&HomeBookmarkCard> = safe_cards
                .iter()
                .filter(|card| normalize_group(&card.group_name) == *group)
                .collect();
            if group_cards.is_empty() {
                continue;
            }
            let esc_group = escape_html(group);
            let group_actions_html = if !is_private && group != DEFAULT_BOOKMARK_GROUP {
                format!(
                    r#"<div class="group-actions"><button type="button" class="grp-act-btn" data-grp-act="rename" data-group="{esc_group}" title="Grubu yeniden adlandır">Ad Değiştir</button><button type="button" class="grp-act-btn" data-grp-act="delete" data-group="{esc_group}" data-armed="0" title="Grubu sil (yer imleri Genel'e taşınır)">Grubu Sil</button></div>"#
                )
            } else {
                String::new()
            };
            let _ = write!(
                html,
                r#"      <div class="group-section" data-group="{esc_group}">
        <div class="group-hdr-bar">
          <div class="group-hdr" role="button" tabindex="0" aria-expanded="true"><svg class="group-chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="6 9 12 15 18 9"/></svg><span>{esc_group}</span><span class="group-count">{count}</span></div>
          {group_actions_html}
        </div>
        <div class="grid">
"#,
                count = group_cards.len(),
            );

            for card in group_cards {
                let esc_url = escape_html(card.url.trim());
                let esc_title = escape_html(display_title(card));
                let esc_domain = escape_html(display_domain(card));
                let esc_card_group = escape_html(group);
                let stagger_i = bm_anim_idx.min(14);
                bm_anim_idx += 1;

                let _ = write!(
                    html,
                    r#"          <div class="card" draggable="false" style="--i:{stagger_i}" data-url="{esc_url}" data-title="{esc_title}" data-group="{esc_card_group}">
            <div class="card-top">
            <a class="card-link" draggable="false" href="{esc_url}" data-nav="{esc_url}" title="{esc_title}">
              <div class="ico-box">"#
                );

                if let Some(uri) = take_budgeted_favicon(
                    card.favicon_data_uri.as_deref(),
                    &mut favicon_budget_left,
                ) {
                    let esc_uri = escape_html(uri);
                    let _ = write!(html, r#"<img draggable="false" src="{esc_uri}" alt="">"#);
                } else {
                    let letter = monogram_char(display_title(card), display_domain(card));
                    let color = monogram_color(display_domain(card));
                    let _ = write!(
                        html,
                        r#"<span class="mono" style="background:{color}">{}</span>"#,
                        escape_html(&letter)
                    );
                }

                let _ = write!(
                    html,
                    r#"</div>
              <div class="meta">
                <div class="title">{esc_title}</div>
                <div class="domain">{esc_domain}</div>
              </div>
            </a>
            <div class="card-actions">
              <button type="button" class="act-btn" data-act="edit" title="Düzenle" aria-label="Düzenle"><svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11.5 2.5a1.5 1.5 0 0 1 2.1 2.1L5.2 13l-2.7.5.5-2.7z"/></svg></button>
              <button type="button" class="act-btn" data-act="move" title="Grup Değiştir" aria-label="Grup Değiştir"><svg width="11" height="11" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 5h9l-2.5-2.5M13 11H4l2.5 2.5"/></svg></button>
              <button type="button" class="act-btn" data-act="remove" title="Sil" aria-label="Sil"><svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg></button>
            </div>
            </div>
          </div>
"#
                );
            }

            html.push_str("        </div>\n      </div>\n");
        }
        html.push_str("    </div>\n");
    }

    html.push_str("  </section>\n");

    let hidden_top_count = if is_private { 0 } else { opts.hidden_top_sites_count };
    if !safe_top_sites.is_empty() || hidden_top_count > 0 {
        let restore_btn_html = if hidden_top_count > 0 {
            format!(
                r#"<button type="button" class="btn btn-sm" id="restoreTopSitesBtn">Gizlenenleri Geri Yükle ({hidden_top_count})</button>"#
            )
        } else {
            r#"<button type="button" class="btn btn-sm" id="restoreTopSitesBtn" hidden>Gizlenenleri Geri Yükle (0)</button>"#.to_string()
        };
        let _ = write!(
            html,
            r#"  <section class="top-sites" id="topSitesWrap" data-hidden-count="{hidden_top_count}" aria-label="Hızlı Erişim">
    <div class="top-sites-head">
      <h2 class="section-title">Hızlı Erişim</h2>
      {restore_btn_html}
    </div>
    <div class="undo-banner" id="topUndoBanner" hidden><span id="topUndoText"></span><button type="button" class="btn btn-sm btn-accent" id="topUndoBtn">Geri Al</button></div>
    <div class="top-sites-grid">
"#
        );
        for (top_idx, site) in safe_top_sites.into_iter().enumerate() {
            let esc_url = escape_html(site.url.trim());
            let domain = url::Url::parse(site.url.trim())
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_else(|| site.url.trim().to_string());
            let title = if site.title.trim().is_empty() {
                domain.as_str()
            } else {
                site.title.trim()
            };
            let esc_title = escape_html(title);
            let stagger_i = top_idx.min(14);
            let _ = write!(
                html,
                r#"      <div class="top-tile" draggable="false" style="--i:{stagger_i}" data-nav="{esc_url}">
        <button type="button" class="top-tile-rm" data-rm-top="{esc_url}" title="Hızlı Erişim'den Kaldır" aria-label="Kaldır"><svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg></button>
        <a class="top-tile-link" draggable="false" href="{esc_url}" data-nav="{esc_url}" title="{esc_title}">
          <div class="ico-box">"#
            );
            if let Some(uri) = take_budgeted_favicon(
                site.favicon_data_uri.as_deref(),
                &mut favicon_budget_left,
            ) {
                let esc_uri = escape_html(uri);
                let _ = write!(html, r#"<img draggable="false" src="{esc_uri}" alt="">"#);
            } else {
                let letter = monogram_char(title, &domain);
                let color = monogram_color(&domain);
                let _ = write!(
                    html,
                    r#"<span class="mono" style="background:{color}">{}</span>"#,
                    escape_html(&letter)
                );
            }
            let _ = write!(
                html,
                r#"</div>
          <span class="top-tile-title">{esc_title}</span>
        </a>
      </div>
"#
            );
        }
        html.push_str("    </div>\n  </section>\n");
    }

    let _ = write!(
        html,
        r##"</div>
<script>
(function(){{
  const GROUPS={groups_json};
  const HOME_SUGGESTIONS={suggestions_json};
  const ANIM_SCALE={anim_scale:.2};
  const SCROLL_KEY="anvil_home_scroll";
  const GROUP_KEY="anvil_home_active_group";
  const COLLAPSED_KEY="anvil_home_collapsed_groups";
  const liveEl=document.getElementById("homeLive");
  const announce=(msg)=>{{if(liveEl){{liveEl.textContent="";setTimeout(()=>{{liveEl.textContent=msg||"";}},20);}}}};
  const saveHomeState=()=>{{
    try{{
      sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));
      const activePill=document.querySelector("#groupPills .pill.active");
      sessionStorage.setItem(GROUP_KEY,(activePill&&activePill.getAttribute("data-group"))||"*");
      const collapsed=Array.from(document.querySelectorAll(".group-section.collapsed")).map((s)=>s.getAttribute("data-group")).filter(Boolean);
      sessionStorage.setItem(COLLAPSED_KEY,JSON.stringify(collapsed));
    }}catch(_){{}}
  }};
  const restoreHomeState=()=>{{
    try{{
      const rawCol=sessionStorage.getItem(COLLAPSED_KEY);
      if(rawCol){{
        const arr=JSON.parse(rawCol);
        if(Array.isArray(arr)){{
          const set=new Set(arr);
          document.querySelectorAll(".group-section").forEach((sec)=>{{
            const g=sec.getAttribute("data-group");
            if(g&&set.has(g)){{
              sec.classList.add("collapsed");
              const hdr=sec.querySelector(".group-hdr");
              if(hdr)hdr.setAttribute("aria-expanded","false");
            }}
          }});
        }}
      }}
      const savedGroup=sessionStorage.getItem(GROUP_KEY);
      if(savedGroup&&savedGroup!=="*"){{
        const pill=Array.from(document.querySelectorAll("#groupPills .pill")).find((p)=>p.getAttribute("data-group")===savedGroup);
        if(pill){{
          document.querySelectorAll("#groupPills .pill").forEach((x)=>x.classList.toggle("active",x===pill));
          document.querySelectorAll(".group-section").forEach((sec)=>{{sec.hidden=sec.getAttribute("data-group")!==savedGroup;}});
        }}
      }}
      const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);
      if(y>0)window.scrollTo(0,y);
    }}catch(_){{}}
  }};
  window.addEventListener("scroll",saveHomeState,{{passive:true}});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreHomeState);else restoreHomeState();
  const post=(m)=>{{saveHomeState();try{{window.chrome.webview.postMessage(JSON.stringify(m));}}catch(_){{}}}};
  let homeErrTimer=null;
  const homeErr=document.getElementById("homeErr");
  window.__anvilHomeError=(msg)=>{{
    if(!homeErr)return;
    homeErr.textContent=msg||"İşlem tamamlanamadı.";
    homeErr.hidden=false;
    if(homeErrTimer)clearTimeout(homeErrTimer);
    homeErrTimer=setTimeout(()=>{{homeErr.hidden=true;}},6000);
  }};
  const normalizeUrl=(raw)=>{{
    let u=(raw||"").trim();
    if(!u)return null;
    if(!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(u)&&u.includes(".")&&!/\s/.test(u)){{u="https://"+u;}}
    try{{
      const p=new URL(u);
      if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;
    }}catch(_){{}}
    return null;
  }};
  const updClock=()=>{{
    const d=new Date(),h=d.getHours();
    const g=document.getElementById("greeting"),c=document.getElementById("clock");
    if(g)g.textContent=h>=5&&h<12?"Günaydın":h>=12&&h<18?"İyi günler":"İyi akşamlar";
    if(c)c.textContent=d.toLocaleTimeString("tr-TR",{{hour:"2-digit",minute:"2-digit"}});
  }};
  updClock();setInterval(updClock,15000);
  const sf=document.getElementById("searchForm"),si=document.getElementById("searchInput"),sw=document.getElementById("searchWrap"),sl=document.getElementById("homeSuggestList");
  let suggestItems=[];
  let suggestIdx=-1;
  let blurTimer=null;
  const closeSuggest=()=>{{
    if(blurTimer){{clearTimeout(blurTimer);blurTimer=null;}}
    suggestItems=[];
    suggestIdx=-1;
    if(sl){{sl.hidden=true;sl.textContent="";}}
    if(si){{si.setAttribute("aria-expanded","false");si.removeAttribute("aria-activedescendant");}}
  }};
  const highlightSuggest=(idx)=>{{
    if(!sl||suggestItems.length===0){{suggestIdx=-1;return;}}
    const next=((idx%suggestItems.length)+suggestItems.length)%suggestItems.length;
    suggestIdx=next;
    const rows=sl.querySelectorAll(".home-suggest-item");
    rows.forEach((el,i)=>{{
      const on=i===suggestIdx;
      el.classList.toggle("active",on);
      el.setAttribute("aria-selected",on?"true":"false");
      if(on){{
        if(si)si.setAttribute("aria-activedescendant",el.id);
        if(typeof el.scrollIntoView==="function")el.scrollIntoView({{block:"nearest"}});
      }}
    }});
  }};
  const renderSuggest=(rawQuery,showAllWhenEmpty)=>{{
    if(!sl||!si||!Array.isArray(HOME_SUGGESTIONS)||HOME_SUGGESTIONS.length===0){{closeSuggest();return;}}
    const qRaw=(rawQuery||"").trim();
    const qTr=qRaw.toLocaleLowerCase("tr-TR");
    const qEn=qRaw.toLowerCase();
    if(!qRaw&&!showAllWhenEmpty){{closeSuggest();return;}}
    const matchText=(s)=>{{
      if(!s)return false;
      return s.toLocaleLowerCase("tr-TR").includes(qTr)||s.toLowerCase().includes(qEn);
    }};
    const matched=HOME_SUGGESTIONS.filter((item)=>{{
      if(!qRaw)return true;
      return matchText(item.title)||matchText(item.url)||matchText(item.domain);
    }}).slice(0,8);
    if(matched.length===0){{closeSuggest();return;}}
    suggestItems=matched;
    suggestIdx=-1;
    sl.textContent="";
    matched.forEach((item,i)=>{{
      const btn=document.createElement("button");
      btn.type="button";
      btn.className="home-suggest-item";
      btn.id="homeSuggestOpt-"+i;
      btn.setAttribute("role","option");
      btn.setAttribute("aria-selected","false");
      const titleEl=document.createElement("span");
      titleEl.className="home-suggest-title";
      titleEl.textContent=item.title||item.domain||item.url;
      const urlEl=document.createElement("span");
      urlEl.className="home-suggest-url";
      urlEl.textContent=item.domain||item.url;
      btn.appendChild(titleEl);
      btn.appendChild(urlEl);
      btn.addEventListener("mouseenter",()=>highlightSuggest(i));
      btn.addEventListener("mousedown",(ev)=>{{
        ev.preventDefault();
        closeSuggest();
        post({{type:"navigate",url:item.url}});
      }});
      sl.appendChild(btn);
    }});
    sl.hidden=false;
    si.setAttribute("aria-expanded","true");
    si.removeAttribute("aria-activedescendant");
  }};
  if(si){{
    si.addEventListener("input",()=>renderSuggest(si.value,false));
    si.addEventListener("focus",()=>{{if(blurTimer){{clearTimeout(blurTimer);blurTimer=null;}}if(si.value.trim())renderSuggest(si.value,false);}});
    si.addEventListener("blur",()=>{{if(blurTimer)clearTimeout(blurTimer);blurTimer=setTimeout(closeSuggest,120);}});
    si.addEventListener("keydown",(e)=>{{
      if(e.key==="ArrowDown"){{
        e.preventDefault();
        if(!sl||sl.hidden){{
          renderSuggest(si.value,true);
          if(suggestItems.length>0)highlightSuggest(0);
        }}else if(suggestItems.length>0){{
          highlightSuggest(suggestIdx+1);
        }}
      }}else if(e.key==="ArrowUp"){{
        if(sl&&!sl.hidden&&suggestItems.length>0){{
          e.preventDefault();
          highlightSuggest(suggestIdx<=0?suggestItems.length-1:suggestIdx-1);
        }}
      }}else if(e.key==="Escape"){{
        if(sl&&!sl.hidden){{
          e.preventDefault();
          e.stopPropagation();
          closeSuggest();
        }}
      }}else if(e.key==="Enter"){{
        if(sl&&!sl.hidden&&suggestIdx>=0&&suggestItems[suggestIdx]){{
          e.preventDefault();
          const targetUrl=suggestItems[suggestIdx].url;
          closeSuggest();
          post({{type:"navigate",url:targetUrl}});
        }}
      }}
    }});
  }}
  document.addEventListener("mousedown",(e)=>{{
    if(sw&&!sw.contains(e.target))closeSuggest();
  }});
  if(sf&&si)sf.addEventListener("submit",(e)=>{{e.preventDefault();closeSuggest();const q=si.value.trim();if(q)post({{type:"search",query:q}});}});
  const sb=document.getElementById("settingsBtn");
  if(sb)sb.addEventListener("click",()=>post({{type:"open_settings"}}));
  const af=document.getElementById("addForm"),gs=document.getElementById("bmGroup"),ng=document.getElementById("bmNewGroup"),afe=document.getElementById("addFormErr");
  const openAdd=()=>{{if(!af)return;af.hidden=false;if(afe)afe.hidden=true;const u=document.getElementById("bmUrl");if(u)u.focus();}};
  const closeOverlays=()=>{{
    if(af)af.hidden=true;
    if(afe)afe.hidden=true;
    document.querySelectorAll(".move-box,.edit-box").forEach((el)=>el.remove());
  }};
  const reducedMotion=()=>ANIM_SCALE===0||Boolean(window.matchMedia&&window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const animMs=(ms)=>Math.max(16,Math.round(ms*ANIM_SCALE));
  const clearFlipStyles=(el)=>{{
    if(el._flipTimer){{clearTimeout(el._flipTimer);el._flipTimer=null;}}
    el.style.transition="";
    el.style.transform="";
  }};
  const animateFlip=(items,mutate)=>{{
    const first=new Map();
    items.forEach((el)=>{{
      if(!el||el.classList.contains("is-dragging-float")||el.classList.contains("is-removing"))return;
      first.set(el,el.getBoundingClientRect());
    }});
    mutate();
    if(reducedMotion())return;
    const moved=[];
    first.forEach((fr,el)=>{{
      if(!el.isConnected)return;
      const lr=el.getBoundingClientRect();
      const dx=fr.left-lr.left,dy=fr.top-lr.top;
      if(Math.abs(dx)>0.5||Math.abs(dy)>0.5){{
        if(el._flipTimer){{clearTimeout(el._flipTimer);el._flipTimer=null;}}
        el.style.animation="none";
        el.style.transition="none";
        el.style.transform="translate3d("+dx+"px,"+dy+"px,0)";
        moved.push(el);
      }}
    }});
    if(moved.length===0)return;
    const flipMs=animMs(240);
    void document.body.offsetHeight;
    moved.forEach((el)=>{{
      el.style.transition="transform "+flipMs+"ms cubic-bezier(0.22, 1, 0.36, 1)";
      el.style.transform="translate3d(0, 0, 0)";
      el._flipTimer=setTimeout(()=>clearFlipStyles(el),flipMs+25);
    }});
  }};
  const updateGroupCounts=()=>{{
    document.querySelectorAll(".group-section").forEach((sec)=>{{
      const cnt=sec.querySelector(".group-count");
      if(cnt)cnt.textContent=String(sec.querySelectorAll(".card:not(.is-removing)").length);
    }});
  }};
  const syncGroupSelect=()=>{{
    if(!gs)return;
    const prev=gs.value;
    gs.textContent="";
    GROUPS.forEach((g)=>{{
      const o=document.createElement("option");
      o.value=g;o.textContent=g;
      gs.appendChild(o);
    }});
    const no=document.createElement("option");
    no.value="__new__";no.textContent="+ Yeni grup...";
    gs.appendChild(no);
    if(prev&&(prev==="__new__"||GROUPS.includes(prev)))gs.value=prev;
    else gs.value="Genel";
  }};
  const removeGroupPill=(group)=>{{
    document.querySelectorAll("#groupPills .pill").forEach((p)=>{{
      if(p.getAttribute("data-group")===group)p.remove();
    }});
    const hasActive=document.querySelector("#groupPills .pill.active");
    if(!hasActive){{
      const allPill=document.querySelector('#groupPills .pill[data-group="*"]');
      if(allPill)allPill.classList.add("active");
      document.querySelectorAll(".group-section").forEach((sec)=>{{sec.hidden=false;}});
    }}
    if(group!=="Genel"){{
      const idx=GROUPS.indexOf(group);
      if(idx!==-1)GROUPS.splice(idx,1);
      syncGroupSelect();
    }}
    saveHomeState();
  }};
  const renderEmptyBookmarks=()=>{{
    const bmSec=document.querySelector('section[aria-label="Yer İmleri"]');
    if(!bmSec||bmSec.querySelector(".empty"))return;
    const empty=document.createElement("div");empty.className="empty";
    const ico=document.createElement("div");ico.className="empty-ico";ico.setAttribute("aria-hidden","true");
    const svgNS="http://www.w3.org/2000/svg";
    const svg=document.createElementNS(svgNS,"svg");
    svg.setAttribute("width","24");svg.setAttribute("height","24");svg.setAttribute("viewBox","0 0 24 24");
    svg.setAttribute("fill","none");svg.setAttribute("stroke","currentColor");svg.setAttribute("stroke-width","1.8");
    svg.setAttribute("stroke-linecap","round");svg.setAttribute("stroke-linejoin","round");
    const path=document.createElementNS(svgNS,"path");
    path.setAttribute("d","M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z");
    svg.appendChild(path);ico.appendChild(svg);
    const p=document.createElement("p");p.textContent="Sık kullandığınız siteleri gruplayarak buraya sabitleyin.";
    const btn=document.createElement("button");btn.type="button";btn.className="btn btn-primary";btn.id="emptyAddBtn";btn.textContent="+ İlk Yer İmini Ekle";
    btn.addEventListener("click",openAdd);
    empty.appendChild(ico);empty.appendChild(p);empty.appendChild(btn);
    bmSec.appendChild(empty);
  }};
  const pruneEmptySection=(sec)=>{{
    if(!sec||sec.querySelectorAll(".card").length>0)return;
    const group=sec.getAttribute("data-group")||"Genel";
    sec.remove();
    removeGroupPill(group);
    const wrap=document.getElementById("groupsWrap");
    if(wrap&&wrap.querySelectorAll(".card").length===0){{
      wrap.remove();
      const allPill=document.querySelector('#groupPills .pill[data-group="*"]');
      if(allPill){{
        document.querySelectorAll("#groupPills .pill").forEach((x)=>x.classList.toggle("active",x===allPill));
      }}
      renderEmptyBookmarks();
    }}
  }};
  let suppressClickUntil=0;
  let drag=null;
  let settling=false;
  const cleanupDragDom=(d)=>{{
    if(d.placeholder&&d.placeholder.parentElement)d.placeholder.remove();
    d.item.classList.remove("is-dragging-float");
    d.item.style.left="";
    d.item.style.top="";
    d.item.style.width="";
    d.item.style.height="";
    d.item.style.transform="";
    d.item.style.transition="";
    document.body.classList.remove("anvil-dragging");
    document.querySelectorAll(".group-section.drag-over").forEach((el)=>el.classList.remove("drag-over"));
  }};
  const cancelDrag=()=>{{
    if(!drag)return;
    const d=drag;drag=null;
    if(!d.active)return;
    try{{if(d.item.releasePointerCapture)d.item.releasePointerCapture(d.pointerId);}}catch(_){{}}
    if(d.origNext&&d.origNext.parentElement===d.origParent)d.origParent.insertBefore(d.item,d.origNext);
    else if(d.origParent)d.origParent.appendChild(d.item);
    cleanupDragDom(d);
    updateGroupCounts();
  }};
  document.addEventListener("keydown",(e)=>{{
    const tag=(e.target&&e.target.tagName)||"";
    const typing=tag==="INPUT"||tag==="TEXTAREA"||tag==="SELECT";
    if(e.key==="/"&&!typing&&!e.ctrlKey&&!e.metaKey&&!e.altKey&&si){{
      e.preventDefault();si.focus();si.select();
    }}else if(e.key==="Escape"){{
      if(drag&&drag.active){{e.preventDefault();cancelDrag();return;}}
      closeOverlays();
    }}
  }});
  document.addEventListener("dragstart",(e)=>{{
    if(e.target&&e.target.closest&&e.target.closest(".top-tile,.card"))e.preventDefault();
  }});
  const tab=document.getElementById("toggleAddBtn"),eab=document.getElementById("emptyAddBtn"),cab=document.getElementById("cancelAddBtn");
  if(tab)tab.addEventListener("click",()=>{{if(af)af.hidden?openAdd():(af.hidden=true);}});
  if(eab)eab.addEventListener("click",openAdd);
  if(cab)cab.addEventListener("click",()=>{{if(af)af.hidden=true;if(afe)afe.hidden=true;}});
  if(gs&&ng)gs.addEventListener("change",()=>{{const isNew=gs.value==="__new__";ng.hidden=!isNew;if(isNew)ng.focus();}});
  if(af)af.addEventListener("submit",(e)=>{{
    e.preventDefault();
    const rawUrl=(document.getElementById("bmUrl").value||"").trim();
    const url=normalizeUrl(rawUrl);
    if(!url){{
      if(afe){{afe.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";afe.hidden=false;}}
      return;
    }}
    if(afe)afe.hidden=true;
    const title=(document.getElementById("bmTitle").value||"").trim();
    const group=gs&&gs.value==="__new__"?(ng.value||"").trim():(gs?gs.value:"Genel");
    post({{type:"add_bookmark",url,title,group_name:group||"Genel"}});
    af.reset();if(ng)ng.hidden=true;af.hidden=true;
  }});
  const groupPillsEl=document.getElementById("groupPills");
  if(groupPillsEl)groupPillsEl.addEventListener("click",(e)=>{{
    const p=e.target.closest(".pill");
    if(!p)return;
    const target=p.getAttribute("data-group");
    groupPillsEl.querySelectorAll(".pill").forEach((x)=>x.classList.toggle("active",x===p));
    document.querySelectorAll(".group-section").forEach((sec)=>{{
      sec.hidden=target!=="*"&&sec.getAttribute("data-group")!==target;
    }});
    saveHomeState();
  }});
  const openLink=(u,newTab)=>{{if(!u)return;post({{type:newTab?"open_new_tab":"navigate",url:u}});}};
  const topWrap=document.getElementById("topSitesWrap");
  let lastHiddenTopUrl=null;
  let undoTimer=null;
  const restoreTopBtn=document.getElementById("restoreTopSitesBtn");
  const topUndoBanner=document.getElementById("topUndoBanner");
  const topUndoText=document.getElementById("topUndoText");
  const topUndoBtn=document.getElementById("topUndoBtn");
  if(restoreTopBtn)restoreTopBtn.addEventListener("click",()=>post({{type:"restore_hidden_top_sites"}}));
  if(topUndoBtn)topUndoBtn.addEventListener("click",()=>{{
    if(lastHiddenTopUrl){{
      const u=lastHiddenTopUrl;lastHiddenTopUrl=null;
      if(topUndoBanner)topUndoBanner.hidden=true;
      post({{type:"unhide_top_site",url:u}});
    }}
  }});
  if(topWrap){{
    topWrap.addEventListener("click",(e)=>{{
      if(Date.now()<suppressClickUntil){{e.preventDefault();e.stopPropagation();return;}}
      if(e.target.closest("#restoreTopSitesBtn,#topUndoBtn,#topUndoBanner"))return;
      const rm=e.target.closest(".top-tile-rm");
      if(rm){{
        e.preventDefault();e.stopPropagation();
        const url=rm.getAttribute("data-rm-top");
        const tile=rm.closest(".top-tile");
        if(!url||!tile||tile.classList.contains("is-removing"))return;
        const titleEl=tile.querySelector(".top-tile-title");
        const tileTitle=(titleEl&&titleEl.textContent)||url;
        post({{type:"remove_top_site",url}});
        lastHiddenTopUrl=url;
        const nextHidden=Number(topWrap.getAttribute("data-hidden-count")||0)+1;
        topWrap.setAttribute("data-hidden-count",String(nextHidden));
        if(restoreTopBtn){{restoreTopBtn.textContent="Gizlenenleri Geri Yükle ("+nextHidden+")";restoreTopBtn.hidden=false;}}
        if(topUndoBanner&&topUndoText){{
          topUndoText.textContent=tileTitle+" hızlı erişimden gizlendi.";
          topUndoBanner.hidden=false;
          if(undoTimer)clearTimeout(undoTimer);
          undoTimer=setTimeout(()=>{{topUndoBanner.hidden=true;}},8000);
        }}
        tile.classList.add("is-removing");
        const delay=reducedMotion()?0:animMs(185);
        setTimeout(()=>{{
          const grid=tile.parentElement;
          const siblings=grid?Array.from(grid.querySelectorAll(".top-tile")).filter((el)=>el!==tile):[];
          animateFlip(siblings,()=>{{tile.remove();}});
        }},delay);
        return;
      }}
      const a=e.target.closest(".top-tile-link,.top-tile");
      if(!a)return;
      e.preventDefault();
      openLink(a.getAttribute("data-nav"),e.ctrlKey||e.metaKey);
    }});
    topWrap.addEventListener("auxclick",(e)=>{{
      if(e.button!==1||Date.now()<suppressClickUntil)return;
      const a=e.target.closest(".top-tile-link,.top-tile");
      if(!a)return;
      e.preventDefault();
      openLink(a.getAttribute("data-nav"),true);
    }});
    topWrap.addEventListener("keydown",(e)=>{{
      if(!e.ctrlKey||!e.shiftKey||e.altKey||e.metaKey||(e.key!=="ArrowLeft"&&e.key!=="ArrowRight"))return;
      const link=e.target.closest(".top-tile-link");
      if(!link)return;
      const tile=link.closest(".top-tile");
      const grid=tile&&tile.parentElement;
      if(!tile||!grid)return;
      e.preventDefault();
      const tiles=Array.from(grid.querySelectorAll(".top-tile:not(.is-removing)"));
      const idx=tiles.indexOf(tile);
      const nextIdx=e.key==="ArrowLeft"?idx-1:idx+1;
      if(nextIdx<0||nextIdx>=tiles.length)return;
      const target=tiles[nextIdx];
      animateFlip(tiles,()=>{{
        if(e.key==="ArrowLeft")grid.insertBefore(tile,target);
        else grid.insertBefore(tile,target.nextSibling);
      }});
      link.focus();
      const urls=Array.from(grid.querySelectorAll(".top-tile:not(.is-removing)")).map((el)=>el.getAttribute("data-nav")).filter(Boolean);
      if(urls.length>0)post({{type:"reorder_top_sites",ordered_urls:urls}});
      const titleEl=tile.querySelector(".top-tile-title");
      announce(((titleEl&&titleEl.textContent)||"Öğe")+" "+(nextIdx+1)+". sıraya taşındı.");
    }});
  }}
  const gw=document.getElementById("groupsWrap");
  if(gw){{
    gw.addEventListener("click",(e)=>{{
      if(Date.now()<suppressClickUntil){{e.preventDefault();e.stopPropagation();return;}}
      const grpBtn=e.target.closest(".grp-act-btn");
      if(grpBtn){{
        e.stopPropagation();
        const act=grpBtn.getAttribute("data-grp-act");
        const groupName=grpBtn.getAttribute("data-group");
        const bar=grpBtn.closest(".group-hdr-bar");
        if(!groupName||groupName==="Genel"||!bar)return;
        if(act==="delete"){{
          if(grpBtn.getAttribute("data-armed")==="1"){{
            grpBtn.setAttribute("data-armed","0");
            post({{type:"delete_bookmark_group",name:groupName}});
          }}else{{
            grpBtn.setAttribute("data-armed","1");
            grpBtn.textContent="Emin misiniz?";
            setTimeout(()=>{{if(grpBtn.getAttribute("data-armed")==="1"){{grpBtn.setAttribute("data-armed","0");grpBtn.textContent="Grubu Sil";}}}},4000);
          }}
          return;
        }}
        if(act==="rename"){{
          const ex=bar.querySelector(".grp-rename-box");
          if(ex){{ex.remove();return;}}
          const box=document.createElement("div");box.className="grp-rename-box";
          const inp=document.createElement("input");inp.type="text";inp.value=groupName;inp.maxLength=64;inp.setAttribute("aria-label","Yeni grup adı");
          const ok=document.createElement("button");ok.type="button";ok.className="btn btn-sm btn-accent";ok.textContent="Kaydet";
          const cancel=document.createElement("button");cancel.type="button";cancel.className="btn btn-sm";cancel.textContent="Vazgeç";
          const submit=()=>{{
            const nn=inp.value.trim();
            if(nn&&nn!==groupName)post({{type:"rename_bookmark_group",old_name:groupName,new_name:nn}});
            box.remove();
          }};
          ok.addEventListener("click",submit);
          cancel.addEventListener("click",()=>box.remove());
          inp.addEventListener("keydown",(ev)=>{{if(ev.key==="Enter"){{ev.preventDefault();submit();}}else if(ev.key==="Escape"){{ev.preventDefault();box.remove();}}}});
          box.appendChild(inp);box.appendChild(ok);box.appendChild(cancel);
          bar.appendChild(box);
          inp.focus();inp.select();
          return;
        }}
        return;
      }}
      const hdr=e.target.closest(".group-hdr");
      if(hdr){{
        const sec=hdr.closest(".group-section");
        if(sec){{
          const collapsed=sec.classList.toggle("collapsed");
          hdr.setAttribute("aria-expanded",collapsed?"false":"true");
          saveHomeState();
        }}
        return;
      }}
      const btn=e.target.closest(".act-btn");
      if(btn){{
        e.stopPropagation();
        const card=btn.closest(".card"),url=card&&card.getAttribute("data-url");
        if(!card||!url)return;
        const act=btn.getAttribute("data-act");
        if(act==="remove"){{
          if(card.classList.contains("is-removing"))return;
          post({{type:"remove_bookmark",url}});
          card.classList.add("is-removing");
          const delay=reducedMotion()?0:animMs(185);
          setTimeout(()=>{{
            const grid=card.parentElement;
            const sec=card.closest(".group-section");
            const siblings=grid?Array.from(grid.querySelectorAll(".card")).filter((el)=>el!==card):[];
            animateFlip(siblings,()=>{{card.remove();}});
            updateGroupCounts();
            pruneEmptySection(sec);
          }},delay);
          return;
        }}
        if(act==="move"){{
          const ex=card.querySelector(".move-box");
          closeOverlays();
          if(ex)return;
          const box=document.createElement("div");box.className="move-box";
          const sel=document.createElement("select");
          const cur=card.getAttribute("data-group")||"Genel";
          GROUPS.forEach((g)=>{{const o=document.createElement("option");o.value=g;o.textContent=g;if(g===cur)o.selected=true;sel.appendChild(o);}});
          const no=document.createElement("option");no.value="__new__";no.textContent="+ Yeni grup...";sel.appendChild(no);
          const inp=document.createElement("input");inp.type="text";inp.placeholder="Grup adı";inp.hidden=true;
          sel.addEventListener("change",()=>{{inp.hidden=sel.value!=="__new__";if(!inp.hidden)inp.focus();}});
          const submitMove=()=>{{
            const gn=(sel.value==="__new__"?inp.value:sel.value).trim()||"Genel";
            post({{type:"move_bookmark_group",url,group_name:gn}});
            box.remove();
          }};
          const onMoveKey=(ev)=>{{if(ev.key==="Enter"){{ev.preventDefault();submitMove();}}else if(ev.key==="Escape"){{ev.preventDefault();box.remove();}}}};
          sel.addEventListener("keydown",onMoveKey);inp.addEventListener("keydown",onMoveKey);
          const ok=document.createElement("button");ok.type="button";ok.className="btn btn-sm btn-accent";ok.textContent="Taşı";
          ok.addEventListener("click",submitMove);
          box.appendChild(sel);box.appendChild(inp);box.appendChild(ok);
          card.appendChild(box);
          sel.focus();
          return;
        }}
        if(act==="edit"){{
          const ex=card.querySelector(".edit-box");
          closeOverlays();
          if(ex)return;
          const box=document.createElement("div");box.className="edit-box";
          const uInp=document.createElement("input");uInp.type="text";uInp.value=url;uInp.placeholder="URL";
          const tInp=document.createElement("input");tInp.type="text";tInp.value=card.getAttribute("data-title")||"";tInp.placeholder="Başlık";
          const sel=document.createElement("select");
          const cur=card.getAttribute("data-group")||"Genel";
          GROUPS.forEach((g)=>{{const o=document.createElement("option");o.value=g;o.textContent=g;if(g===cur)o.selected=true;sel.appendChild(o);}});
          const no=document.createElement("option");no.value="__new__";no.textContent="+ Yeni grup...";sel.appendChild(no);
          const gInp=document.createElement("input");gInp.type="text";gInp.placeholder="Yeni grup adı";gInp.hidden=true;
          sel.addEventListener("change",()=>{{gInp.hidden=sel.value!=="__new__";if(!gInp.hidden)gInp.focus();}});
          const errEl=document.createElement("div");errEl.className="form-err";errEl.hidden=true;
          const row=document.createElement("div");row.className="edit-row";
          const cancel=document.createElement("button");cancel.type="button";cancel.className="btn btn-sm";cancel.textContent="Vazgeç";
          cancel.addEventListener("click",()=>box.remove());
          const submitEdit=()=>{{
            const nu=normalizeUrl(uInp.value);
            if(!nu){{errEl.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";errEl.hidden=false;return;}}
            errEl.hidden=true;
            const gn=(sel.value==="__new__"?gInp.value:sel.value).trim()||"Genel";
            post({{type:"edit_bookmark",old_url:url,url:nu,title:(tInp.value||"").trim(),group_name:gn}});
            box.remove();
          }};
          const onEditKey=(ev)=>{{if(ev.key==="Enter"){{ev.preventDefault();submitEdit();}}else if(ev.key==="Escape"){{ev.preventDefault();box.remove();}}}};
          [uInp,tInp,sel,gInp].forEach((el)=>el.addEventListener("keydown",onEditKey));
          const save=document.createElement("button");save.type="button";save.className="btn btn-sm btn-accent";save.textContent="Kaydet";
          save.addEventListener("click",submitEdit);
          row.appendChild(cancel);row.appendChild(save);
          box.appendChild(uInp);box.appendChild(tInp);box.appendChild(sel);box.appendChild(gInp);box.appendChild(errEl);box.appendChild(row);
          card.appendChild(box);
          tInp.focus();
          return;
        }}
        return;
      }}
      const a=e.target.closest(".card-link");
      if(a){{
        e.preventDefault();
        openLink(a.getAttribute("data-nav"),e.ctrlKey||e.metaKey);
      }}
    }});
    gw.addEventListener("auxclick",(e)=>{{
      if(e.button!==1||Date.now()<suppressClickUntil)return;
      const a=e.target.closest(".card-link");
      if(!a)return;
      e.preventDefault();
      openLink(a.getAttribute("data-nav"),true);
    }});
    gw.addEventListener("keydown",(e)=>{{
      const hdr=e.target.closest(".group-hdr");
      if(hdr&&(e.key==="Enter"||e.key===" ")){{
        e.preventDefault();hdr.click();return;
      }}
      if(e.ctrlKey&&e.shiftKey&&!e.altKey&&!e.metaKey&&(e.key==="ArrowLeft"||e.key==="ArrowRight")){{
        const link=e.target.closest(".card-link");
        if(!link)return;
        const card=link.closest(".card");
        const grid=card&&card.parentElement;
        if(!card||!grid)return;
        e.preventDefault();
        const cards=Array.from(grid.querySelectorAll(".card:not(.is-removing)"));
        const idx=cards.indexOf(card);
        const nextIdx=e.key==="ArrowLeft"?idx-1:idx+1;
        if(nextIdx<0||nextIdx>=cards.length)return;
        const target=cards[nextIdx];
        animateFlip(cards,()=>{{
          if(e.key==="ArrowLeft")grid.insertBefore(card,target);
          else grid.insertBefore(card,target.nextSibling);
        }});
        link.focus();
        const urls=Array.from(gw.querySelectorAll(".card:not(.is-removing)")).map((el)=>el.getAttribute("data-url")).filter(Boolean);
        if(urls.length>0)post({{type:"reorder_bookmarks",ordered_urls:urls}});
        const title=card.getAttribute("data-title")||"Yer imi";
        announce(title+" "+(nextIdx+1)+". sıraya taşındı.");
      }}
    }});
  }}
  const onPointerDown=(e)=>{{
    if(e.button!==0||drag||settling)return;
    if(e.target.closest(".act-btn,.top-tile-rm,.edit-box,.move-box,input,select,button"))return;
    const item=e.target.closest(".top-tile,.card");
    if(!item||item.classList.contains("is-removing"))return;
    drag={{
      kind:item.classList.contains("top-tile")?"top":"card",
      item,
      pointerId:e.pointerId,
      startX:e.clientX,
      startY:e.clientY,
      active:false,
      placeholder:null,
      rect:null,
      origParent:null,
      origNext:null,
      origIndex:-1,
      srcGroup:item.getAttribute("data-group")||"Genel",
      lastSwapEl:null,
      lastSwapAt:0,
    }};
  }};
  const hitBox=(r,x,y)=>x>=r.left&&x<=r.right&&y>=r.top&&y<=r.bottom;
  const onPointerMove=(e)=>{{
    if(!drag||e.pointerId!==drag.pointerId)return;
    let dx=e.clientX-drag.startX,dy=e.clientY-drag.startY;
    if(!drag.active){{
      if(Math.hypot(dx,dy)<6)return;
      drag.active=true;
      suppressClickUntil=Date.now()+120;
      const item=drag.item;
      const preRect=item.getBoundingClientRect();
      closeOverlays();
      const rect=item.getBoundingClientRect();
      if(Math.abs(rect.left-preRect.left)>0.5||Math.abs(rect.top-preRect.top)>0.5){{
        drag.startX+=rect.left-preRect.left;
        drag.startY+=rect.top-preRect.top;
        dx=e.clientX-drag.startX;
        dy=e.clientY-drag.startY;
      }}
      drag.rect=rect;
      drag.origParent=item.parentElement;
      drag.origNext=item.nextSibling;
      drag.origIndex=Array.from(drag.origParent.children).indexOf(item);
      const ph=document.createElement("div");
      ph.className="drag-placeholder";
      ph.style.width=rect.width+"px";
      ph.style.height=rect.height+"px";
      drag.origParent.insertBefore(ph,item);
      drag.placeholder=ph;
      item.style.left=rect.left+"px";
      item.style.top=rect.top+"px";
      item.style.width=rect.width+"px";
      item.style.height=rect.height+"px";
      document.body.appendChild(item);
      item.style.animation="none";
      item.classList.add("is-dragging-float");
      document.body.classList.add("anvil-dragging");
      try{{if(item.setPointerCapture)item.setPointerCapture(e.pointerId);}}catch(_){{}}
    }}
    const scale=reducedMotion()?1:1.035;
    const tilt=(!reducedMotion()&&document.body.classList.contains("comic-paper"))?" rotate(-1.2deg)":"";
    drag.item.style.transform="translate3d("+dx+"px,"+dy+"px,0) scale("+scale+")"+tilt;
    const now=Date.now();
    if(drag.kind==="top"){{
      const grid=drag.placeholder.parentElement;
      if(!grid)return;
      const tiles=Array.from(grid.querySelectorAll(".top-tile:not(.is-removing)"));
      const target=tiles.find((el)=>hitBox(el.getBoundingClientRect(),e.clientX,e.clientY));
      if(!target||(target===drag.lastSwapEl&&now-drag.lastSwapAt<180))return;
      const phIdx=Array.from(grid.children).indexOf(drag.placeholder);
      const tIdx=Array.from(grid.children).indexOf(target);
      animateFlip(tiles,()=>{{
        if(phIdx<tIdx)grid.insertBefore(drag.placeholder,target.nextSibling);
        else grid.insertBefore(drag.placeholder,target);
      }});
      drag.lastSwapEl=target;
      drag.lastSwapAt=now;
      return;
    }}
    const groupsEl=document.getElementById("groupsWrap");
    if(!groupsEl)return;
    const sections=Array.from(groupsEl.querySelectorAll(".group-section")).filter((sec)=>!sec.hidden);
    const targetSec=sections.find((sec)=>hitBox(sec.getBoundingClientRect(),e.clientX,e.clientY));
    const curPhSec=drag.placeholder.closest(".group-section");
    sections.forEach((sec)=>sec.classList.toggle("drag-over",Boolean(targetSec&&sec===targetSec&&sec!==curPhSec)));
    if(!targetSec)return;
    if(targetSec.classList.contains("collapsed")){{
      targetSec.classList.remove("collapsed");
      const hdr=targetSec.querySelector(".group-hdr");
      if(hdr)hdr.setAttribute("aria-expanded","true");
    }}
    const targetGrid=targetSec.querySelector(".grid");
    if(!targetGrid)return;
    const allCards=Array.from(groupsEl.querySelectorAll(".card:not(.is-removing)"));
    const gridCards=Array.from(targetGrid.querySelectorAll(".card:not(.is-removing)"));
    const targetCard=gridCards.find((el)=>hitBox(el.getBoundingClientRect(),e.clientX,e.clientY));
    if(targetCard){{
      if(targetCard===drag.lastSwapEl&&now-drag.lastSwapAt<180)return;
      const sameGrid=drag.placeholder.parentElement===targetGrid;
      const tr=targetCard.getBoundingClientRect();
      animateFlip(allCards,()=>{{
        if(sameGrid){{
          const phIdx=Array.from(targetGrid.children).indexOf(drag.placeholder);
          const tIdx=Array.from(targetGrid.children).indexOf(targetCard);
          if(phIdx<tIdx)targetGrid.insertBefore(drag.placeholder,targetCard.nextSibling);
          else targetGrid.insertBefore(drag.placeholder,targetCard);
        }}else if(e.clientX<tr.left+tr.width/2){{
          targetGrid.insertBefore(drag.placeholder,targetCard);
        }}else{{
          targetGrid.insertBefore(drag.placeholder,targetCard.nextSibling);
        }}
      }});
      drag.lastSwapEl=targetCard;
      drag.lastSwapAt=now;
    }}else if(drag.placeholder.parentElement!==targetGrid){{
      animateFlip(allCards,()=>{{targetGrid.appendChild(drag.placeholder);}});
      drag.lastSwapEl=null;
      drag.lastSwapAt=now;
    }}
  }};
  const onPointerUp=(e)=>{{
    if(!drag||e.pointerId!==drag.pointerId)return;
    if(!drag.active){{drag=null;return;}}
    suppressClickUntil=Date.now()+120;
    const cur=drag;drag=null;settling=true;
    const destRect=cur.placeholder.getBoundingClientRect();
    const targetDx=destRect.left-cur.rect.left;
    const targetDy=destRect.top-cur.rect.top;
    let done=false;
    const finalize=()=>{{
      if(done)return;
      done=true;
      const phParent=cur.placeholder&&cur.placeholder.parentElement;
      if(phParent)phParent.insertBefore(cur.item,cur.placeholder);
      else if(cur.origParent)cur.origParent.appendChild(cur.item);
      cleanupDragDom(cur);
      settling=false;
      if(cur.kind==="top"){{
        const newIdx=Array.from(cur.origParent.children).indexOf(cur.item);
        if(newIdx!==cur.origIndex){{
          const wrap=document.getElementById("topSitesWrap");
          const urls=wrap?Array.from(wrap.querySelectorAll(".top-tile:not(.is-removing)")).map((el)=>el.getAttribute("data-nav")).filter(Boolean):[];
          if(urls.length>0)post({{type:"reorder_top_sites",ordered_urls:urls}});
        }}
        return;
      }}
      const destSec=cur.item.closest(".group-section");
      const destGroup=(destSec&&destSec.getAttribute("data-group"))||"Genel";
      const srcUrl=cur.item.getAttribute("data-url")||"";
      const newParent=cur.item.parentElement;
      const newIdx=newParent?Array.from(newParent.children).indexOf(cur.item):-1;
      const movedGroup=destGroup!==cur.srcGroup;
      const movedOrder=movedGroup||newIdx!==cur.origIndex;
      if(movedGroup&&srcUrl){{
        cur.item.setAttribute("data-group",destGroup);
        updateGroupCounts();
        const srcSec=cur.origParent&&cur.origParent.closest(".group-section");
        if(srcSec&&srcSec!==destSec)pruneEmptySection(srcSec);
        post({{type:"move_bookmark_group",url:srcUrl,group_name:destGroup,no_reload:true}});
      }}
      if(movedOrder){{
        const groupsEl=document.getElementById("groupsWrap");
        const urls=groupsEl?Array.from(groupsEl.querySelectorAll(".card:not(.is-removing)")).map((el)=>el.getAttribute("data-url")).filter(Boolean):[];
        if(urls.length>0)post({{type:"reorder_bookmarks",ordered_urls:urls}});
      }}
    }};
    if(reducedMotion()){{
      finalize();
      return;
    }}
    const dropMs=animMs(180);
    cur.item.style.transition="transform "+dropMs+"ms cubic-bezier(0.22, 1, 0.36, 1)";
    cur.item.style.transform="translate3d("+targetDx+"px,"+targetDy+"px,0) scale(1)";
    cur.item.addEventListener("transitionend",finalize,{{once:true}});
    setTimeout(finalize,dropMs+40);
  }};
  const onPointerCancel=(e)=>{{
    if(!drag||e.pointerId!==drag.pointerId)return;
    cancelDrag();
  }};
  document.addEventListener("pointerdown",onPointerDown);
  window.addEventListener("pointermove",onPointerMove);
  window.addEventListener("pointerup",onPointerUp);
  window.addEventListener("pointercancel",onPointerCancel);
  window.addEventListener("blur",cancelDrag);
  document.addEventListener("visibilitychange",()=>{{if(document.hidden)cancelDrag();}});
  document.addEventListener("lostpointercapture",(e)=>{{
    if(drag&&drag.active&&!settling&&e.pointerId===drag.pointerId)cancelDrag();
  }});
  const restoreSessBtn=document.getElementById("restoreSessionBtn");
  const dismissSessBtn=document.getElementById("dismissSessionBtn");
  const recBanner=document.getElementById("recoveryBanner");
  if(restoreSessBtn)restoreSessBtn.addEventListener("click",()=>post({{type:"restore_unclean_session"}}));
  if(dismissSessBtn)dismissSessBtn.addEventListener("click",()=>{{
    if(recBanner)recBanner.hidden=true;
    post({{type:"dismiss_unclean_session"}});
  }});
  const dismissOnbBtn=document.getElementById("dismissOnboardingBtn");
  const welcomeCard=document.getElementById("welcomeCard");
  if(dismissOnbBtn)dismissOnbBtn.addEventListener("click",()=>{{
    if(welcomeCard)welcomeCard.hidden=true;
    post({{type:"dismiss_onboarding"}});
  }});
  const welcomeImportBtn=document.getElementById("welcomeImportBtn");
  if(welcomeImportBtn)welcomeImportBtn.addEventListener("click",()=>post({{type:"import_chrome_all"}}));
  const welcomeDefBtn=document.getElementById("welcomeDefaultBtn");
  if(welcomeDefBtn)welcomeDefBtn.addEventListener("click",()=>post({{type:"open_default_apps_settings"}}));
  const welcomeThemeGrid=document.getElementById("welcomeThemeGrid");
  if(welcomeThemeGrid)welcomeThemeGrid.addEventListener("click",(e)=>{{
    const sw=e.target.closest("[data-welcome-theme]");
    if(!sw)return;
    const tid=sw.getAttribute("data-welcome-theme");
    if(tid)post({{type:"set_theme",theme_id:tid}});
  }});
}})();
</script>
</body>
</html>
"##
    );

    html
}

pub(crate) fn theme_body_class(theme_id: crate::theme::ThemeId) -> &'static str {
    use crate::theme::ThemeId;
    match theme_id {
        ThemeId::SwissInk => "theme-swiss-ink",
        ThemeId::SwissNocturne => "theme-swiss-nocturne",
        ThemeId::SwissBlueprint => "theme-swiss-blueprint",
        ThemeId::SwissNewsprint => "comic-paper",
        ThemeId::SunsetGlass => "theme-sunset-glass",
        ThemeId::DawnApricotGlass => "theme-dawn-apricot",
        ThemeId::VelvetEspressoGlass => "theme-velvet-espresso",
        ThemeId::DuskSplitGlass => "theme-dusk-split",
    }
}

pub(crate) fn render_internal_theme_signature_css(theme_id: crate::theme::ThemeId) -> &'static str {
    use crate::theme::ThemeId;
    match theme_id {
        ThemeId::SwissInk => r#"
.theme-swiss-ink .backdrop{opacity:1;background:repeating-linear-gradient(90deg,transparent 0,transparent 119px,rgba(20,20,19,0.035) 119px,rgba(20,20,19,0.035) 120px);}
.theme-swiss-ink .panel,.theme-swiss-ink .nav,.theme-swiss-ink .crash-card{background:#FAF9F6;border:1px solid #D6D3CB;}
.theme-swiss-ink .panel h2,.theme-swiss-ink .hdr h1{border-left:3px solid var(--accent);padding-left:9px;}
.theme-swiss-ink .entry:hover,.theme-swiss-ink .theme-card:hover,.theme-swiss-ink .btn:hover:not(:disabled){border-color:#141413;}
"#,
        ThemeId::SwissNocturne => r#"
.theme-swiss-nocturne .backdrop{opacity:1;background:radial-gradient(rgba(242,239,233,0.045) 1px,transparent 1px);background-size:18px 18px;}
.theme-swiss-nocturne .panel,.theme-swiss-nocturne .nav,.theme-swiss-nocturne .crash-card{background:#171715;border:1px solid #2C2B27;}
.theme-swiss-nocturne .panel h2::before,.theme-swiss-nocturne .hdr h1::before{content:"";display:inline-block;width:6px;height:6px;background:#FF4500;margin-right:8px;vertical-align:middle;}
.theme-swiss-nocturne .entry:hover,.theme-swiss-nocturne .theme-card:hover{background:#1F1F1C;border-color:#3A3934;}
"#,
        ThemeId::SwissBlueprint => r#"
.theme-swiss-blueprint .backdrop{opacity:1;background:linear-gradient(rgba(0,71,171,0.045) 1px,transparent 1px),linear-gradient(90deg,rgba(0,71,171,0.045) 1px,transparent 1px),linear-gradient(rgba(0,71,171,0.085) 1px,transparent 1px),linear-gradient(90deg,rgba(0,71,171,0.085) 1px,transparent 1px);background-size:16px 16px,16px 16px,80px 80px,80px 80px;}
.theme-swiss-blueprint .panel,.theme-swiss-blueprint .nav,.theme-swiss-blueprint .crash-card{background:#FFFFFF;border:1.5px solid #CBD5E1;}
.theme-swiss-blueprint .panel h2,.theme-swiss-blueprint .hdr h1{color:#0047AB;border-bottom:1.5px solid #0047AB;padding-bottom:6px;}
.theme-swiss-blueprint .entry:hover,.theme-swiss-blueprint .theme-card:hover{border-color:#0047AB;box-shadow:3px 3px 0 rgba(0,71,171,0.16);}
"#,
        ThemeId::SwissNewsprint => r#"
.comic-paper .backdrop{opacity:1;background:radial-gradient(rgba(31,26,23,0.085) 1.15px,transparent 1.15px);background-size:11px 11px;}
.comic-paper .panel,.comic-paper .nav,.comic-paper .crash-card{border:2px solid #1F1A17;border-radius:4px;background:#F6F2EA;box-shadow:4px 4px 0 #1F1A17;}
.comic-paper .entry,.comic-paper .list-row,.comic-paper .theme-card{border:2px solid #1F1A17;border-radius:4px;background:#FFFDF7;box-shadow:3px 3px 0 #1F1A17;}
.comic-paper .entry:hover,.comic-paper .theme-card:hover{transform:translate(-1px,-1px);box-shadow:4px 4px 0 #1F1A17;border-color:#1F1A17;}
.comic-paper .btn,.comic-paper .filter-chip,.comic-paper .seg,.comic-paper .pill-badge,.comic-paper .status-banner{border:2px solid #1F1A17;border-radius:4px;box-shadow:2px 2px 0 #1F1A17;font-weight:700;}
.comic-paper .btn:hover:not(:disabled),.comic-paper .filter-chip:hover{transform:translate(-1px,-1px);box-shadow:3px 3px 0 #1F1A17;border-color:#1F1A17;background:#FFFDF7;}
.comic-paper .btn:active:not(:disabled){transform:translate(1px,1px);box-shadow:1px 1px 0 #1F1A17;}
.comic-paper .btn-primary,.comic-paper .filter-chip.active,.comic-paper .seg-btn.active{background:#26533B;border-color:#1F1A17;color:#FFFFFF;}
.comic-paper .btn-primary:hover:not(:disabled){background:#1F4531;color:#FFFFFF;filter:none;}
.comic-paper .inp,.comic-paper .sel,.comic-paper .textarea,.comic-paper .search-box{border:2px solid #1F1A17;border-radius:3px;background:#FFFDF7;box-shadow:2px 2px 0 #1F1A17;}
.comic-paper .panel h2,.comic-paper .hdr h1{text-transform:uppercase;letter-spacing:0.04em;font-weight:800;border-bottom:2px solid #1F1A17;}
"#,
        ThemeId::SunsetGlass => r#"
.theme-sunset-glass .panel,.theme-sunset-glass .nav,.theme-sunset-glass .crash-card{box-shadow:var(--spec-shadow),0 10px 28px rgba(0,0,0,0.30);}
.theme-sunset-glass .entry:hover,.theme-sunset-glass .theme-card:hover{box-shadow:var(--spec-shadow),0 8px 22px rgba(249,115,22,0.16);}
"#,
        ThemeId::DawnApricotGlass => r#"
.theme-dawn-apricot .panel,.theme-dawn-apricot .nav,.theme-dawn-apricot .crash-card{box-shadow:inset 0 1px 0 rgba(255,255,255,0.95),0 8px 24px rgba(45,24,30,0.08);}
.theme-dawn-apricot .entry:hover,.theme-dawn-apricot .theme-card:hover{box-shadow:inset 0 1px 0 rgba(255,255,255,0.98),0 8px 20px rgba(234,88,12,0.12);}
"#,
        ThemeId::VelvetEspressoGlass => r#"
.theme-velvet-espresso .panel,.theme-velvet-espresso .nav,.theme-velvet-espresso .crash-card{box-shadow:inset 0 1px 0 rgba(245,158,11,0.28),0 10px 28px rgba(0,0,0,0.38);}
.theme-velvet-espresso .entry:hover,.theme-velvet-espresso .theme-card:hover{border-color:rgba(245,158,11,0.62);box-shadow:0 8px 22px rgba(245,158,11,0.15);}
"#,
        ThemeId::DuskSplitGlass => r#"
.theme-dusk-split .panel,.theme-dusk-split .nav,.theme-dusk-split .crash-card{box-shadow:var(--spec-shadow),0 10px 28px rgba(0,0,0,0.36);}
.theme-dusk-split .entry:hover,.theme-dusk-split .theme-card:hover{box-shadow:var(--spec-shadow),-4px 0 14px rgba(168,85,247,0.18),4px 0 14px rgba(251,146,60,0.18);}
"#,
    }
}

fn render_theme_signature_css(theme_id: crate::theme::ThemeId) -> &'static str {
    use crate::theme::ThemeId;
    match theme_id {
        ThemeId::SwissInk => r#"
.theme-swiss-ink .backdrop{opacity:1;background:repeating-linear-gradient(90deg,transparent 0,transparent 119px,rgba(20,20,19,0.035) 119px,rgba(20,20,19,0.035) 120px);}
.theme-swiss-ink .top-tile,.theme-swiss-ink .card{position:relative;background:#FAF9F6;border:1px solid #D6D3CB;}
.theme-swiss-ink .top-tile::before,.theme-swiss-ink .card::before{content:"";position:absolute;top:0;left:0;right:0;height:3px;background:var(--accent);border-radius:var(--card-r) var(--card-r) 0 0;pointer-events:none;z-index:1;transform-origin:left center;transform:scaleX(0.24);transition:transform calc(240ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1);}
.theme-swiss-ink .top-tile:hover::before,.theme-swiss-ink .top-tile:focus-within::before,.theme-swiss-ink .card:hover::before,.theme-swiss-ink .card:focus-within::before{transform:scaleX(1);}
.theme-swiss-ink .top-tile:hover,.theme-swiss-ink .top-tile:focus-within,.theme-swiss-ink .card:hover,.theme-swiss-ink .card:focus-within{border-color:#141413;transform:translateY(-2px);box-shadow:none;}
.theme-swiss-ink .top-tile:hover .ico-box,.theme-swiss-ink .card:hover .ico-box{border-color:#141413;}
.theme-swiss-ink .section-title{border-left:3px solid var(--accent);padding-left:9px;letter-spacing:0.02em;text-transform:uppercase;font-size:13px;font-weight:700;}
.theme-swiss-ink .is-dragging-float{border:2px solid #141413!important;box-shadow:0 12px 24px rgba(20,20,19,0.16)!important;}
.theme-swiss-ink .is-dragging-float::before{transform:scaleX(1)!important;}
.theme-swiss-ink .home-suggest{background:#FAF9F6;border:1px solid #141413;border-radius:var(--ctrl-r);box-shadow:0 8px 20px rgba(20,20,19,0.12);}
.theme-swiss-ink .home-suggest-item:hover,.theme-swiss-ink .home-suggest-item.active{background:#EAE7DF;border-color:#141413;}
body.theme-swiss-ink.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-swiss-ink.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-swiss-ink.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-swiss-ink.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::SwissNocturne => r#"
.theme-swiss-nocturne .backdrop{opacity:1;background:radial-gradient(rgba(242,239,233,0.045) 1px,transparent 1px);background-size:18px 18px;}
.theme-swiss-nocturne .top-tile,.theme-swiss-nocturne .card{position:relative;background:#171715;border:1px solid #2C2B27;}
.theme-swiss-nocturne .top-tile::before,.theme-swiss-nocturne .card::before{content:"";position:absolute;top:0;left:0;width:10px;height:10px;border-top:2px solid #3A3934;border-left:2px solid #3A3934;border-top-left-radius:var(--card-r);pointer-events:none;z-index:1;transform-origin:top left;transition:transform calc(210ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),border-color calc(180ms * var(--anim-scale)) ease;}
.theme-swiss-nocturne .top-tile::after,.theme-swiss-nocturne .card::after{content:"";position:absolute;bottom:0;right:0;width:10px;height:10px;border-bottom:2px solid #3A3934;border-right:2px solid #3A3934;border-bottom-right-radius:var(--card-r);pointer-events:none;z-index:1;transform-origin:bottom right;transition:transform calc(210ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),border-color calc(180ms * var(--anim-scale)) ease;}
.theme-swiss-nocturne .top-tile:hover::before,.theme-swiss-nocturne .top-tile:focus-within::before,.theme-swiss-nocturne .card:hover::before,.theme-swiss-nocturne .card:focus-within::before{transform:translate(-1px,-1px) scale(1.35);border-color:#FF4500;}
.theme-swiss-nocturne .top-tile:hover::after,.theme-swiss-nocturne .top-tile:focus-within::after,.theme-swiss-nocturne .card:hover::after,.theme-swiss-nocturne .card:focus-within::after{transform:translate(1px,1px) scale(1.35);border-color:#FF4500;}
.theme-swiss-nocturne .top-tile:hover,.theme-swiss-nocturne .top-tile:focus-within,.theme-swiss-nocturne .card:hover,.theme-swiss-nocturne .card:focus-within{background:#1F1F1C;border-color:#3A3934;transform:translateY(-3px);box-shadow:none;}
.theme-swiss-nocturne .top-tile:hover .ico-box,.theme-swiss-nocturne .card:hover .ico-box{border-color:#FF4500;}
.theme-swiss-nocturne .section-title{display:inline-flex;align-items:center;gap:8px;font-size:13px;font-weight:700;letter-spacing:0.06em;text-transform:uppercase;}
.theme-swiss-nocturne .section-title::before{content:"";width:6px;height:6px;background:#FF4500;flex:none;pointer-events:none;}
.theme-swiss-nocturne .is-dragging-float::before{transform:translate(-1px,-1px) scale(1.35)!important;border-color:#FF4500!important;}
.theme-swiss-nocturne .is-dragging-float::after{transform:translate(1px,1px) scale(1.35)!important;border-color:#FF4500!important;}
.theme-swiss-nocturne .home-suggest{background:#171715;border:1px solid #3A3934;border-radius:var(--ctrl-r);box-shadow:0 10px 26px rgba(0,0,0,0.48);}
.theme-swiss-nocturne .home-suggest-item:hover,.theme-swiss-nocturne .home-suggest-item.active{background:#1F1F1C;border-color:#FF4500;}
body.theme-swiss-nocturne.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-swiss-nocturne.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-swiss-nocturne.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-swiss-nocturne.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::SwissBlueprint => r#"
.theme-swiss-blueprint .backdrop{opacity:1;background:linear-gradient(rgba(0,71,171,0.045) 1px,transparent 1px),linear-gradient(90deg,rgba(0,71,171,0.045) 1px,transparent 1px),linear-gradient(rgba(0,71,171,0.085) 1px,transparent 1px),linear-gradient(90deg,rgba(0,71,171,0.085) 1px,transparent 1px);background-size:16px 16px,16px 16px,80px 80px,80px 80px;}
.theme-swiss-blueprint .top-tile,.theme-swiss-blueprint .card{position:relative;background:#FFFFFF;border:1.5px solid #CBD5E1;}
.theme-swiss-blueprint .top-tile::before,.theme-swiss-blueprint .card::before{content:"";position:absolute;inset:3px;pointer-events:none;z-index:1;opacity:.6;background:linear-gradient(#0047AB,#0047AB) left top/7px 1.5px no-repeat,linear-gradient(#0047AB,#0047AB) left top/1.5px 7px no-repeat,linear-gradient(#0047AB,#0047AB) right top/7px 1.5px no-repeat,linear-gradient(#0047AB,#0047AB) right top/1.5px 7px no-repeat,linear-gradient(#0047AB,#0047AB) left bottom/7px 1.5px no-repeat,linear-gradient(#0047AB,#0047AB) left bottom/1.5px 7px no-repeat,linear-gradient(#0047AB,#0047AB) right bottom/7px 1.5px no-repeat,linear-gradient(#0047AB,#0047AB) right bottom/1.5px 7px no-repeat;transition:opacity calc(180ms * var(--anim-scale)) ease,inset calc(180ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1);}
.theme-swiss-blueprint .top-tile:hover::before,.theme-swiss-blueprint .top-tile:focus-within::before,.theme-swiss-blueprint .card:hover::before,.theme-swiss-blueprint .card:focus-within::before{opacity:1;inset:2px;}
.theme-swiss-blueprint .top-tile:hover,.theme-swiss-blueprint .top-tile:focus-within,.theme-swiss-blueprint .card:hover,.theme-swiss-blueprint .card:focus-within{border-color:#0047AB;box-shadow:3px 3px 0 rgba(0,71,171,0.16);transform:translateY(-2px);}
.theme-swiss-blueprint .top-tile:hover .ico-box,.theme-swiss-blueprint .card:hover .ico-box{border-color:#0047AB;background:#EBF2FC;}
.theme-swiss-blueprint .section-title{display:inline-block;border-bottom:1.5px solid #0047AB;padding-bottom:3px;color:#0047AB;font-size:13.5px;font-weight:700;letter-spacing:0.04em;text-transform:uppercase;}
.theme-swiss-blueprint .drag-placeholder{border:1.5px dashed #0047AB;background:linear-gradient(rgba(0,71,171,0.10) 1px,transparent 1px),linear-gradient(90deg,rgba(0,71,171,0.10) 1px,transparent 1px),#EBF2FC;background-size:12px 12px;}
.theme-swiss-blueprint .is-dragging-float{border:1.5px solid #0047AB!important;box-shadow:5px 5px 0 rgba(0,71,171,0.20)!important;}
.theme-swiss-blueprint .is-dragging-float::before{opacity:1!important;inset:2px!important;}
.theme-swiss-blueprint .home-suggest{background:#FFFFFF;border:1.5px solid #0047AB;border-radius:var(--ctrl-r);box-shadow:3px 3px 0 rgba(0,71,171,0.16);}
.theme-swiss-blueprint .home-suggest-item:hover,.theme-swiss-blueprint .home-suggest-item.active{background:#EBF2FC;border-color:#0047AB;}
body.theme-swiss-blueprint.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-swiss-blueprint.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-swiss-blueprint.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-swiss-blueprint.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::SwissNewsprint => r#"
.comic-paper .backdrop{opacity:1;background:radial-gradient(rgba(31,26,23,0.085) 1.15px,transparent 1.15px);background-size:11px 11px;}
.comic-paper .top-tile,.comic-paper .card{position:relative;border:2px solid #1F1A17;border-radius:4px;background:#F6F2EA;box-shadow:4px 4px 0 #1F1A17;}
.comic-paper .top-tile::after,.comic-paper .card::after{content:"";position:absolute;inset:0;border-radius:2px;pointer-events:none;background:radial-gradient(rgba(31,26,23,0.06) 1px,transparent 1px);background-size:8px 8px;opacity:.45;mask-image:linear-gradient(135deg,transparent 62%,#000 100%);-webkit-mask-image:linear-gradient(135deg,transparent 62%,#000 100%);}
.comic-paper .top-tile:hover,.comic-paper .top-tile:focus-within,.comic-paper .card:hover,.comic-paper .card:focus-within{transform:translate(-2px,-2px);box-shadow:6px 6px 0 #1F1A17;border-color:#1F1A17;background:#FFFDF7;}
.comic-paper .top-tile:hover .ico-box,.comic-paper .card:hover .ico-box{transform:translateY(-2px) scale(1.08) rotate(-3deg);}
.comic-paper .top-tile:active,.comic-paper .card:not(:has(.edit-box,.move-box)):active{transform:translate(2px,2px);box-shadow:1px 1px 0 #1F1A17;}
.comic-paper .card:has(.edit-box,.move-box):hover,.comic-paper .card:has(.edit-box,.move-box):focus-within{box-shadow:4px 4px 0 #1F1A17;background:#F6F2EA;}
.comic-paper .is-dragging-float{box-shadow:8px 8px 0 #1F1A17!important;border:2.5px solid #1F1A17!important;background:#FFFDF7!important;}
.comic-paper .drag-placeholder{border:2px dashed #1F1A17;background:radial-gradient(rgba(38,83,59,0.16) 1.2px,transparent 1.2px),rgba(38,83,59,0.08);background-size:8px 8px;border-radius:4px;opacity:1;}
.comic-paper .ico-box{border:2px solid #1F1A17;border-radius:4px;box-shadow:2px 2px 0 #1F1A17;background:#FFFDF7;}
.comic-paper .search-input{border:2px solid #1F1A17;border-radius:4px;box-shadow:4px 4px 0 #1F1A17;background:#FFFDF7;}
.comic-paper .search-input:focus{box-shadow:5px 5px 0 #26533B;border-color:#1F1A17;}
.comic-paper .engine-chip{border:1.5px solid #1F1A17;border-radius:3px;background:#F6F2EA;color:#1F1A17;font-weight:700;}
.comic-paper .btn,.comic-paper .pill,.comic-paper .act-btn,.comic-paper .top-tile-rm{border:2px solid #1F1A17;border-radius:4px;box-shadow:2px 2px 0 #1F1A17;font-weight:700;}
.comic-paper .btn:hover,.comic-paper .btn:focus-visible,.comic-paper .pill:hover,.comic-paper .act-btn:hover,.comic-paper .top-tile-rm:hover,.comic-paper .top-tile-rm:focus-visible{transform:translate(-1px,-1px);box-shadow:3px 3px 0 #1F1A17;border-color:#1F1A17;background:#FFFDF7;}
.comic-paper .btn-primary,.comic-paper .pill.active{background:#26533B;border-color:#1F1A17;color:#FFFFFF;}
.comic-paper .btn-primary:hover,.comic-paper .btn-primary:focus-visible,.comic-paper .pill.active:hover{background:#1F4531;border-color:#1F1A17;color:#FFFFFF;filter:none;}
.comic-paper .btn:active,.comic-paper .pill:active,.comic-paper .act-btn:active{transform:translate(1px,1px);box-shadow:1px 1px 0 #1F1A17;}
.comic-paper .section-title{text-transform:uppercase;letter-spacing:0.06em;font-weight:800;display:inline-block;padding:2px 8px;border:2px solid #1F1A17;background:#FFFDF7;box-shadow:2px 2px 0 #1F1A17;border-radius:3px;}
.comic-paper .group-hdr{font-weight:800;text-transform:uppercase;letter-spacing:0.04em;}
.comic-paper .group-count{border:1.5px solid #1F1A17;font-weight:700;background:#FFFDF7;color:#1F1A17;}
.comic-paper .empty,.comic-paper .add-form{border:2px solid #1F1A17;border-radius:4px;box-shadow:4px 4px 0 #1F1A17;background:#F6F2EA;}
.comic-paper .empty-ico{border:2px solid #1F1A17;border-radius:4px;box-shadow:2px 2px 0 #1F1A17;background:#FFFDF7;}
.comic-paper .field input,.comic-paper .field select,.comic-paper .edit-box input,.comic-paper .edit-box select,.comic-paper .move-box select,.comic-paper .move-box input{border:2px solid #1F1A17;border-radius:3px;background:#FFFDF7;}
.comic-paper .home-suggest{background:#FFFDF7;border:2px solid #1F1A17;border-radius:4px;box-shadow:4px 4px 0 #1F1A17;}
.comic-paper .home-suggest-item{border-radius:3px;}
.comic-paper .home-suggest-item:hover,.comic-paper .home-suggest-item.active{background:#26533B;border-color:#1F1A17;color:#FFFFFF;}
.comic-paper .home-suggest-item:hover .home-suggest-title,.comic-paper .home-suggest-item.active .home-suggest-title,.comic-paper .home-suggest-item:hover .home-suggest-url,.comic-paper .home-suggest-item.active .home-suggest-url{color:#FFFFFF;}
body.comic-paper.anvil-dragging .card:not(.is-dragging-float):hover,body.comic-paper.anvil-dragging .card:not(.is-dragging-float):focus-within,body.comic-paper.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.comic-paper.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;box-shadow:4px 4px 0 #1F1A17;background:#F6F2EA;}
"#,
        ThemeId::SunsetGlass => r#"
.theme-sunset-glass .card-top,.theme-sunset-glass .top-tile-link,.theme-sunset-glass .edit-box,.theme-sunset-glass .move-box{position:relative;z-index:1;}
.theme-sunset-glass .top-tile::before,.theme-sunset-glass .card::before{content:"";position:absolute;inset:0;border-radius:inherit;pointer-events:none;z-index:0;background:linear-gradient(115deg,transparent 20%,rgba(255,237,213,0.11) 44%,rgba(249,115,22,0.10) 52%,transparent 72%);background-size:240% 100%;background-position:140% 0;opacity:.55;transition:background-position calc(580ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1),opacity calc(240ms * var(--anim-scale)) ease;}
.theme-sunset-glass .top-tile:hover::before,.theme-sunset-glass .top-tile:focus-within::before,.theme-sunset-glass .card:hover::before,.theme-sunset-glass .card:focus-within::before{background-position:-60% 0;opacity:1;}
.theme-sunset-glass .top-tile:hover,.theme-sunset-glass .top-tile:focus-within,.theme-sunset-glass .card:hover,.theme-sunset-glass .card:focus-within{background:linear-gradient(180deg,rgba(255,224,198,0.08),transparent 60%),rgba(42,20,30,0.88);box-shadow:var(--spec-shadow),0 14px 32px rgba(0,0,0,0.40),0 0 22px rgba(249,115,22,0.22);transform:translateY(-4px);}
.theme-sunset-glass .top-tile:hover .ico-box,.theme-sunset-glass .card:hover .ico-box{border-color:rgba(249,115,22,0.62);box-shadow:var(--spec-shadow),0 0 14px rgba(249,115,22,0.28);}
.theme-sunset-glass .is-dragging-float::before{background-position:0% 0!important;opacity:1!important;}
body.theme-sunset-glass.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-sunset-glass.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-sunset-glass.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-sunset-glass.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::DawnApricotGlass => r#"
.theme-dawn-apricot .card-top,.theme-dawn-apricot .top-tile-link,.theme-dawn-apricot .edit-box,.theme-dawn-apricot .move-box{position:relative;z-index:1;}
.theme-dawn-apricot .top-tile,.theme-dawn-apricot .card{box-shadow:inset 0 1px 0 rgba(255,255,255,0.95),0 6px 20px rgba(45,24,30,0.06);}
.theme-dawn-apricot .domain{color:#65454E;}
.theme-dawn-apricot .home-suggest-url{color:#5E3F47;}
.theme-dawn-apricot .top-tile::before,.theme-dawn-apricot .card::before{content:"";position:absolute;inset:0;border-radius:inherit;pointer-events:none;z-index:0;background:linear-gradient(115deg,transparent 20%,rgba(255,255,255,0.58) 46%,rgba(234,88,12,0.055) 55%,transparent 74%);background-size:240% 100%;background-position:140% 0;opacity:.58;transition:background-position calc(580ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1),opacity calc(240ms * var(--anim-scale)) ease;}
.theme-dawn-apricot .top-tile:hover::before,.theme-dawn-apricot .top-tile:focus-within::before,.theme-dawn-apricot .card:hover::before,.theme-dawn-apricot .card:focus-within::before{background-position:-60% 0;opacity:1;}
.theme-dawn-apricot .top-tile:hover,.theme-dawn-apricot .top-tile:focus-within,.theme-dawn-apricot .card:hover,.theme-dawn-apricot .card:focus-within{background:linear-gradient(180deg,rgba(255,255,255,0.62),transparent 60%),rgba(255,250,246,0.92);transform:translateY(-4px);box-shadow:inset 0 1px 0 rgba(255,255,255,0.98),0 12px 28px rgba(234,88,12,0.14),0 4px 12px rgba(45,24,30,0.08);}
.theme-dawn-apricot .card:hover .domain,.theme-dawn-apricot .card:focus-within .domain{color:#5E3F47;}
.theme-dawn-apricot .top-tile:hover .ico-box,.theme-dawn-apricot .card:hover .ico-box{border-color:rgba(234,88,12,0.45);box-shadow:inset 0 1px 0 #FFFFFF,0 4px 12px rgba(234,88,12,0.16);}
.theme-dawn-apricot .is-dragging-float::before{background-position:0% 0!important;opacity:1!important;}
body.theme-dawn-apricot.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-dawn-apricot.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-dawn-apricot.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-dawn-apricot.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::VelvetEspressoGlass => r#"
.theme-velvet-espresso .card-top,.theme-velvet-espresso .top-tile-link,.theme-velvet-espresso .edit-box,.theme-velvet-espresso .move-box{position:relative;z-index:1;}
.theme-velvet-espresso .domain{color:#CEB7A2;}
.theme-velvet-espresso .home-suggest-url{color:#CEB7A2;}
.theme-velvet-espresso .top-tile::before,.theme-velvet-espresso .card::before{content:"";position:absolute;inset:0;border-radius:inherit;pointer-events:none;z-index:0;background:linear-gradient(115deg,transparent 22%,rgba(245,158,11,0.10) 45%,rgba(250,243,235,0.07) 52%,transparent 72%);background-size:240% 100%;background-position:140% 0;opacity:.55;transition:background-position calc(580ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1),opacity calc(240ms * var(--anim-scale)) ease;}
.theme-velvet-espresso .top-tile:hover::before,.theme-velvet-espresso .top-tile:focus-within::before,.theme-velvet-espresso .card:hover::before,.theme-velvet-espresso .card:focus-within::before{background-position:-60% 0;opacity:1;}
.theme-velvet-espresso .top-tile:hover,.theme-velvet-espresso .top-tile:focus-within,.theme-velvet-espresso .card:hover,.theme-velvet-espresso .card:focus-within{background:linear-gradient(180deg,rgba(245,158,11,0.07),transparent 60%),rgba(34,21,16,0.92);border-color:rgba(245,158,11,0.65);box-shadow:inset 0 1px 0 rgba(245,158,11,0.38),0 14px 32px rgba(0,0,0,0.46),0 0 18px rgba(245,158,11,0.18);transform:translateY(-4px);}
.theme-velvet-espresso .card:hover .domain,.theme-velvet-espresso .card:focus-within .domain{color:#DCC7B4;}
.theme-velvet-espresso .top-tile:hover .ico-box,.theme-velvet-espresso .card:hover .ico-box{border-color:rgba(245,158,11,0.68);box-shadow:inset 0 1px 0 rgba(250,243,235,0.30),0 0 14px rgba(245,158,11,0.24);}
.theme-velvet-espresso .is-dragging-float::before{background-position:0% 0!important;opacity:1!important;}
body.theme-velvet-espresso.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-velvet-espresso.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-velvet-espresso.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-velvet-espresso.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
        ThemeId::DuskSplitGlass => r#"
.theme-dusk-split .card-top,.theme-dusk-split .top-tile-link,.theme-dusk-split .edit-box,.theme-dusk-split .move-box{position:relative;z-index:1;}
.theme-dusk-split .top-tile::before,.theme-dusk-split .card::before{content:"";position:absolute;inset:0;border-radius:inherit;pointer-events:none;z-index:0;background:linear-gradient(115deg,transparent 18%,rgba(168,85,247,0.13) 42%,rgba(251,146,60,0.13) 56%,transparent 76%);background-size:240% 100%;background-position:140% 0;opacity:.55;transition:background-position calc(580ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1),opacity calc(240ms * var(--anim-scale)) ease;}
.theme-dusk-split .top-tile:hover::before,.theme-dusk-split .top-tile:focus-within::before,.theme-dusk-split .card:hover::before,.theme-dusk-split .card:focus-within::before{background-position:-60% 0;opacity:1;}
.theme-dusk-split .top-tile:hover,.theme-dusk-split .top-tile:focus-within,.theme-dusk-split .card:hover,.theme-dusk-split .card:focus-within{background:linear-gradient(180deg,rgba(255,245,240,0.07),transparent 60%),rgba(34,21,44,0.88);box-shadow:var(--spec-shadow),0 14px 32px rgba(0,0,0,0.44),-5px 0 18px rgba(168,85,247,0.22),5px 0 18px rgba(251,146,60,0.22);transform:translateY(-4px);}
.theme-dusk-split .top-tile:hover .ico-box,.theme-dusk-split .card:hover .ico-box{border-color:rgba(251,146,60,0.62);box-shadow:var(--spec-shadow),-3px 0 10px rgba(168,85,247,0.24),3px 0 10px rgba(251,146,60,0.24);}
.theme-dusk-split .is-dragging-float::before{background-position:0% 0!important;opacity:1!important;}
body.theme-dusk-split.anvil-dragging .card:not(.is-dragging-float):hover,body.theme-dusk-split.anvil-dragging .card:not(.is-dragging-float):focus-within,body.theme-dusk-split.anvil-dragging .top-tile:not(.is-dragging-float):hover,body.theme-dusk-split.anvil-dragging .top-tile:not(.is-dragging-float):focus-within{transform:none!important;}
"#,
    }
}

fn take_budgeted_favicon<'a>(uri: Option<&'a str>, budget_left: &mut usize) -> Option<&'a str> {
    let valid = uri.and_then(sanitize_favicon_data_uri)?;
    let cost = valid.len();
    if cost > *budget_left {
        return None;
    }
    *budget_left -= cost;
    Some(valid)
}

pub(crate) fn build_page_body_class(
    theme_id: crate::theme::ThemeId,
    anim_off: bool,
    game_mode: bool,
) -> String {
    let mut classes = String::from(theme_body_class(theme_id));
    if anim_off {
        classes.push_str(" anim-off");
    }
    if game_mode {
        classes.push_str(" game-mode");
    }
    classes
}

pub(crate) fn theme_base_bg_hex(theme: &ThemeTokens) -> String {
    let base_backdrop = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    theme.bg.opaque_over(base_backdrop).to_hex_rgb()
}

pub(crate) fn theme_danger_colors(theme: &ThemeTokens) -> (&'static str, &'static str) {
    if theme.is_dark {
        ("#F87171", "rgba(248,113,113,.55)")
    } else {
        ("#B91C1C", "rgba(185,28,28,.45)")
    }
}

pub(crate) fn color_to_css(color: Color) -> String {
    if color.a == 0xFF {
        color.to_hex_rgb()
    } else {
        format!(
            "rgba({}, {}, {}, {:.3})",
            color.r,
            color.g,
            color.b,
            color.a as f32 / 255.0
        )
    }
}

fn collect_groups(groups: &[String], bookmarks: &[HomeBookmarkCard]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    seen.insert(DEFAULT_BOOKMARK_GROUP.to_string());
    out.push(DEFAULT_BOOKMARK_GROUP.to_string());
    for g in groups {
        let name = normalize_group(g);
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    for card in bookmarks {
        let name = normalize_group(&card.group_name);
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    out
}

fn normalize_group(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        DEFAULT_BOOKMARK_GROUP.to_string()
    } else {
        trimmed.to_string()
    }
}

fn clean_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    Some(trimmed.chars().take(MAX_FIELD_CHARS).collect())
}

fn clean_group(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        DEFAULT_BOOKMARK_GROUP.to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn clean_group_strict(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    Some(trimmed.chars().take(64).collect())
}

fn validate_reorder_urls(ordered_urls: Vec<String>) -> Option<Vec<String>> {
    if ordered_urls.len() > MAX_REORDER_URLS {
        return None;
    }
    let mut seen = HashSet::new();
    let mut clean = Vec::with_capacity(ordered_urls.len());
    for u in ordered_urls {
        let valid = validate_http_url(&u)?;
        if seen.insert(valid.clone()) {
            clean.push(valid);
        }
    }
    if clean.is_empty() {
        return None;
    }
    Some(clean)
}

pub(crate) fn validate_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_FIELD_CHARS {
        return None;
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some() => Some(trimmed.to_string()),
        _ => None,
    }
}

fn validate_navigation_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case(HOME_PAGE_URL) {
        return Some(HOME_PAGE_URL.to_string());
    }
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return Some("about:blank".to_string());
    }
    validate_http_url(trimmed)
}

fn sanitize_favicon_data_uri(uri: &str) -> Option<&str> {
    let trimmed = uri.trim();
    const ALLOWED_PREFIXES: [&str; 7] = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/jpg;base64,",
        "data:image/webp;base64,",
        "data:image/gif;base64,",
        "data:image/x-icon;base64,",
        "data:image/vnd.microsoft.icon;base64,",
    ];
    let has_allowed_prefix = ALLOWED_PREFIXES.iter().any(|prefix| {
        trimmed
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    });
    let safe_chars = trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(b, b'+' | b'/' | b'=' | b':' | b';' | b',' | b'-' | b'.')
    });
    if has_allowed_prefix && safe_chars {
        Some(trimmed)
    } else {
        None
    }
}

fn display_title(card: &HomeBookmarkCard) -> &str {
    let title = card.title.trim();
    if !title.is_empty() {
        title
    } else {
        display_domain(card)
    }
}

fn display_domain(card: &HomeBookmarkCard) -> &str {
    let domain = card.domain.trim();
    if !domain.is_empty() {
        domain
    } else {
        card.url.trim()
    }
}

fn monogram_char(title: &str, domain: &str) -> String {
    let source = if !title.trim().is_empty() {
        title.trim()
    } else {
        domain.trim()
    };
    let Some(first) = source.chars().next() else {
        return "A".to_string();
    };
    if first == 'i' || source.starts_with("I\u{0307}") {
        "İ".to_string()
    } else {
        first.to_uppercase().collect()
    }
}

fn monogram_color(domain: &str) -> &'static str {
    let hash = domain
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    MONOGRAM_COLORS[hash % MONOGRAM_COLORS.len()]
}

pub(crate) fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn json_for_script_tag<T: Serialize>(value: &T) -> String {
    let raw = serde_json::to_string(value).unwrap_or_else(|_| "[]".to_string());
    raw.replace('<', "\\u003C")
        .replace('>', "\\u003E")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{all_themes, theme_by_id, ThemeId};

    fn sample_cards() -> Vec<HomeBookmarkCard> {
        vec![
            HomeBookmarkCard {
                url: "https://github.com/".to_string(),
                title: "GitHub".to_string(),
                domain: "github.com".to_string(),
                group_name: "Geliştirme".to_string(),
                favicon_data_uri: Some("data:image/png;base64,iVBORw0KGgo=".to_string()),
            },
            HomeBookmarkCard {
                url: "https://www.trt.net.tr/".to_string(),
                title: "İstanbul Haber".to_string(),
                domain: "trt.net.tr".to_string(),
                group_name: "Genel".to_string(),
                favicon_data_uri: None,
            },
        ]
    }

    #[test]
    fn parse_home_message_roundtrip_and_security_validation() {
        assert_eq!(
            parse_home_message(r#"{"type":"search","query":"  rust sqlite  "}"#),
            Some(HomeBridgeMessage::Search {
                query: "rust sqlite".to_string()
            })
        );
        assert_eq!(parse_home_message(r#"{"type":"search","query":"   "}"#), None);

        assert_eq!(
            parse_home_message(r#"{"type":"navigate","url":"https://example.com/"}"#),
            Some(HomeBridgeMessage::Navigate {
                url: "https://example.com/".to_string()
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"navigate","url":"ANVIL://HOME"}"#),
            Some(HomeBridgeMessage::Navigate {
                url: HOME_PAGE_URL.to_string()
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"navigate","url":"javascript:alert(1)"}"#),
            None
        );
        assert_eq!(
            parse_home_message(r#"{"type":"navigate","url":"file:///C:/Windows/cmd.exe"}"#),
            None
        );

        assert_eq!(
            parse_home_message(
                r#"{"type":"add_bookmark","url":"https://docs.rs/","title":"","group_name":"  "}"#
            ),
            Some(HomeBridgeMessage::AddBookmark {
                url: "https://docs.rs/".to_string(),
                title: "docs.rs".to_string(),
                group_name: "Genel".to_string(),
            })
        );
        assert_eq!(
            parse_home_message(
                r#"{"type":"add_bookmark","url":"data:text/html,<h1>x</h1>","title":"Bad","group_name":"Genel"}"#
            ),
            None
        );

        assert_eq!(
            parse_home_message(r#"{"type":"remove_bookmark","url":"https://docs.rs/"}"#),
            Some(HomeBridgeMessage::RemoveBookmark {
                url: "https://docs.rs/".to_string()
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"remove_bookmark","url":"javascript:x"}"#),
            None
        );

        assert_eq!(
            parse_home_message(
                r#"{"type":"move_bookmark_group","url":"https://docs.rs/","group_name":"  Çalışma  "}"#
            ),
            Some(HomeBridgeMessage::MoveBookmarkGroup {
                url: "https://docs.rs/".to_string(),
                group_name: "Çalışma".to_string(),
                no_reload: false,
            })
        );
        assert_eq!(
            parse_home_message(
                r#"{"type":"move_bookmark_group","url":"https://docs.rs/","group_name":"İş","no_reload":true}"#
            ),
            Some(HomeBridgeMessage::MoveBookmarkGroup {
                url: "https://docs.rs/".to_string(),
                group_name: "İş".to_string(),
                no_reload: true,
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"remove_top_site","url":"https://www.rust-lang.org/"}"#),
            Some(HomeBridgeMessage::RemoveTopSite {
                url: "https://www.rust-lang.org/".to_string(),
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"remove_top_site","url":"javascript:alert(1)"}"#),
            None
        );
        assert_eq!(
            parse_home_message(
                r#"{"type":"reorder_top_sites","ordered_urls":["https://a.com/","https://b.com/","https://a.com/"]}"#
            ),
            Some(HomeBridgeMessage::ReorderTopSites {
                ordered_urls: vec!["https://a.com/".to_string(), "https://b.com/".to_string()],
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"reorder_top_sites","ordered_urls":[]}"#),
            None
        );
        assert_eq!(
            parse_home_message(r#"{"type":"open_settings"}"#),
            Some(HomeBridgeMessage::OpenSettings)
        );
        assert_eq!(parse_home_message("{bad json"), None);
    }

    #[test]
    fn render_home_html_covers_all_eight_themes_and_empty_and_private_states() {
        let cards = sample_cards();
        let groups = vec!["Genel".to_string(), "Geliştirme".to_string()];

        for theme in all_themes() {
            let html = render_home_html(theme, "DuckDuckGo", &cards, &groups, false);
            assert!(html.contains("<!DOCTYPE html>"));
            assert!(html.contains("form-action 'none'; base-uri 'none';"));
            assert!(!html.contains("autofocus"));
            assert!(html.contains(&color_to_css(theme.bg)));
            assert!(html.contains(&color_to_css(theme.surface)));
            assert!(html.contains(&color_to_css(theme.fg)));
            assert!(html.contains(&color_to_css(theme.muted_fg)));
            assert!(html.contains(&color_to_css(theme.border)));
            assert!(html.contains(&color_to_css(theme.input_bg)));
            assert!(html.contains(&color_to_css(theme.accent)));
            assert!(html.contains(&color_to_css(theme.accent_soft)));
            assert!(html.contains(&color_to_css(theme.accent_border)));
            if theme.is_swiss() {
                assert!(html.contains("--backdrop-op:0;"));
                assert!(html.contains("--glass:none;"));
                assert!(html.contains("--shadow:none;"));
                assert!(!html.contains("blur(24px)"));
            } else {
                assert!(html.contains("--glass:blur(24px) saturate(160%);"));
                assert!(!html.contains("--backdrop-op:0;"));
            }
            assert!(html.contains(".backdrop{position:fixed;inset:0;pointer-events:none;z-index:0;"));
            assert!(html.contains("html{height:100%;background:var(--bg-base);}"));
            assert!(html.contains("body{min-height:100vh;width:100%;background:transparent;position:relative;"));
            assert!(!html.contains("border:1px dashed"));
            if !theme.is_swiss() {
                assert!(!html.contains("text-transform:uppercase"));
            }
            assert!(html.contains("--spec-top:"));
            assert!(html.contains("anvilFadeUp"));
            assert!(!html.contains("orbFloat"));
            assert!(html.contains("prefers-reduced-motion"));
            assert!(html.contains("DuckDuckGo ile ara veya URL yaz..."));
            assert!(html.contains("data:image/png;base64,iVBORw0KGgo="));
            assert!(html.contains("Geliştirme"));
            assert!(html.contains("Genel"));
            assert!(html.contains("Tümü"));
            assert!(html.contains("+ Yer İmi Ekle"));
            assert!(html.contains("Grup Değiştir"));
            assert!(html.contains("Taşı"));
            assert!(html.contains("Sil"));
            assert!(html.contains("İ"));
            assert!(!html.contains("https://cdn"));
        }

        let empty_html = render_home_html(theme_by_id(ThemeId::SwissNocturne), "Google", &[], &[], true);
        assert!(empty_html.contains("+ İlk Yer İmini Ekle"));
        assert!(empty_html.contains("Gizli Sekme"));
        assert!(empty_html.contains("kaydedilmez"));
        assert!(!empty_html.contains("border:1px dashed"));
    }

    #[test]
    fn render_home_html_strictly_escapes_xss_in_all_user_fields() {
        let xss_group = "</script><script>alert('grp')</script>";
        let xss_title = "<script>alert('title')</script>\"'&";
        let xss_domain = "<img src=x onerror=alert(1)>";
        let cards = vec![
            HomeBookmarkCard {
                url: "https://example.com/?a=1&b=\"><script>alert(2)</script>".to_string(),
                title: xss_title.to_string(),
                domain: xss_domain.to_string(),
                group_name: xss_group.to_string(),
                favicon_data_uri: Some("data:image/svg+xml,<svg onload=alert(3)>".to_string()),
            },
            HomeBookmarkCard {
                url: "javascript:alert(4)".to_string(),
                title: "Evil Link".to_string(),
                domain: "evil".to_string(),
                group_name: "Genel".to_string(),
                favicon_data_uri: None,
            },
        ];

        let html = render_home_html(
            theme_by_id(ThemeId::SwissBlueprint),
            "Brave\"<script>",
            &cards,
            &[xss_group.to_string()],
            false,
        );

        assert!(!html.contains("<script>alert("));
        assert!(!html.contains("<img src=x onerror=alert(1)>"));
        assert!(!html.contains("data:image/svg+xml"));
        assert!(!html.contains("javascript:alert(4)"));
        assert!(!html.contains("Brave\"<script>"));
        assert!(html.contains("&lt;script&gt;alert(&#39;title&#39;)&lt;/script&gt;"));
        assert!(html.contains("\\u003C/script\\u003E"));
        assert!(html.contains("Brave&quot;&lt;script&gt; ile ara veya URL yaz..."));
    }

    #[test]
    fn home_v2_top_sites_new_messages_and_favicon_downscale_work() {
        // Parse new v2 bridge messages.
        assert_eq!(
            parse_home_message(
                r#"{"type":"edit_bookmark","old_url":"https://old.example/","url":"https://new.example/","title":"New","group_name":"İş"}"#
            ),
            Some(HomeBridgeMessage::EditBookmark {
                old_url: "https://old.example/".to_string(),
                url: "https://new.example/".to_string(),
                title: "New".to_string(),
                group_name: "İş".to_string(),
            })
        );
        assert_eq!(
            parse_home_message(
                r#"{"type":"edit_bookmark","old_url":"javascript:1","url":"https://new.example/","title":"Bad","group_name":"Genel"}"#
            ),
            None
        );
        assert_eq!(
            parse_home_message(
                r#"{"type":"reorder_bookmarks","ordered_urls":["https://a.com/","https://b.com/","https://a.com/"]}"#
            ),
            Some(HomeBridgeMessage::ReorderBookmarks {
                ordered_urls: vec!["https://a.com/".to_string(), "https://b.com/".to_string()],
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"reorder_bookmarks","ordered_urls":[]}"#),
            None
        );
        assert_eq!(
            parse_home_message(r#"{"type":"open_new_tab","url":"https://example.org/"}"#),
            Some(HomeBridgeMessage::OpenNewTab {
                url: "https://example.org/".to_string(),
            })
        );

        // Downscale 128x128 PNG down to <= 32x32 data URI.
        let mut img = image::RgbaImage::new(128, 128);
        for px in img.pixels_mut() {
            *px = image::Rgba([0x22, 0xC5, 0x5E, 0xFF]);
        }
        let mut png_bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();
        let data_uri = downscale_favicon_to_data_uri(&png_bytes).expect("data uri");
        assert!(data_uri.starts_with("data:image/png;base64,"));
        assert!(data_uri.len() < 4096);
        assert!(downscale_favicon_to_data_uri(b"bad").is_none());

        // Speed Dial row, dark color-scheme, scrollbars, DnD, edit, collapsible groups, no per-card blur.
        let top_sites = vec![HomeTopSite {
            title: "Rust".to_string(),
            url: "https://www.rust-lang.org/".to_string(),
            favicon_data_uri: Some(data_uri),
        }];
        let html = render_home_html_with_top_sites(
            theme_by_id(ThemeId::SunsetGlass),
            "Google",
            &sample_cards(),
            &["Genel".to_string()],
            &top_sites,
            false,
        );
        assert!(html.contains("color-scheme:dark;"));
        assert!(html.contains("--danger-fg:#F87171;"));
        assert!(html.contains("::-webkit-scrollbar"));
        assert!(html.contains("Hızlı Erişim"));
        assert!(html.contains("top-tile-rm"));
        assert!(html.contains("remove_top_site"));
        assert!(html.contains("reorder_top_sites"));
        assert!(html.contains("animateFlip"));
        assert!(html.contains("is-dragging-float"));
        assert!(html.contains("drag-placeholder"));
        assert!(html.contains("data-act=\"edit\""));
        assert!(html.contains("draggable=\"false\""));
        assert!(!html.contains("draggable=\"true\""));
        assert!(html.contains("reorder_bookmarks"));
        assert!(html.contains("open_new_tab"));
        assert!(html.contains("flex-direction:column;align-items:center;text-align:center;"));
        assert!(html.contains("padding:15px 124px 15px 50px;"));
        assert!(html.contains("class=\"card-top\""));
        assert!(html.contains(".card:has(.edit-box,.move-box) .card-actions"));
        assert!(html.contains(".card:has(.edit-box,.move-box){grid-column:span 2;"));
        assert!(html.contains("__anvilHomeError"));
        assert!(html.contains("group-chev"));
        assert!(html.contains("--anim-scale:1.00;"));
        assert!(html.contains("const ANIM_SCALE=1.00;"));
        assert!(html.contains("anvilTileIn"));
        assert!(html.contains("anvilSlideDown"));
        assert!(html.contains("anvilPanelDrop"));
        let idx_bm = html.find(r#"aria-label="Yer İmleri""#).expect("Yer İmleri section");
        let idx_top = html.find(r#"aria-label="Hızlı Erişim""#).expect("Hızlı Erişim section");
        assert!(idx_bm < idx_top, "Yer İmleri must appear above Hızlı Erişim");
        let off_html = render_home_html_with_options(
            theme_by_id(ThemeId::SunsetGlass),
            "Google",
            &sample_cards(),
            &["Genel".to_string()],
            &top_sites,
            false,
            None,
            AnimationSpeed::Off,
        );
        assert!(off_html.contains("--anim-scale:0.00;"));
        assert!(off_html.contains("const ANIM_SCALE=0.00;"));
        assert!(off_html.contains(r#"class="theme-sunset-glass anim-off""#));
        let comic_off = render_home_html_with_options(
            theme_by_id(ThemeId::SwissNewsprint),
            "Google",
            &sample_cards(),
            &["Genel".to_string()],
            &top_sites,
            false,
            None,
            AnimationSpeed::Off,
        );
        assert!(comic_off.contains(r#"class="comic-paper anim-off""#));
        let smooth_html = render_home_html_with_options(
            theme_by_id(ThemeId::SunsetGlass),
            "Google",
            &sample_cards(),
            &["Genel".to_string()],
            &top_sites,
            false,
            None,
            AnimationSpeed::Smooth,
        );
        assert!(smooth_html.contains("--anim-scale:1.45;"));
        assert!(smooth_html.contains("const ANIM_SCALE=1.45;"));
        assert!(smooth_html.contains(r#"class="theme-sunset-glass""#));
        assert!(!smooth_html.contains(r#"anim-off""#));
        let card_css = html.split(".card{").nth(1).unwrap_or("");
        assert!(!card_css.split('}').next().unwrap_or("").contains("backdrop-filter"));

        // Budget enforcement: > 700 KB total favicon data URIs falls back to monogram cleanly.
        let huge_uri = format!("data:image/png;base64,{}", "A".repeat(400_000));
        let cards_heavy = vec![
            HomeBookmarkCard {
                url: "https://one.example/".to_string(),
                title: "One".to_string(),
                domain: "one.example".to_string(),
                group_name: "Genel".to_string(),
                favicon_data_uri: Some(huge_uri.clone()),
            },
            HomeBookmarkCard {
                url: "https://two.example/".to_string(),
                title: "Two".to_string(),
                domain: "two.example".to_string(),
                group_name: "Genel".to_string(),
                favicon_data_uri: Some(huge_uri),
            },
        ];
        let budgeted = render_home_html(theme_by_id(ThemeId::SwissInk), "Google", &cards_heavy, &[], false);
        assert_eq!(
            budgeted
                .matches("<img draggable=\"false\" src=\"data:image/png;base64,")
                .count(),
            1
        );
    }

    #[test]
    fn swiss_newsprint_enables_comic_book_panel_styling_only_for_d1c() {
        let cards = sample_cards();
        let groups = vec!["Genel".to_string()];

        let comic = render_home_html(
            theme_by_id(ThemeId::SwissNewsprint),
            "Google",
            &cards,
            &groups,
            false,
        );
        assert!(comic.contains(r#"<body class="comic-paper">"#));
        assert!(comic.contains(".comic-paper .top-tile,.comic-paper .card"));
        assert!(comic.contains("box-shadow:4px 4px 0 #1F1A17;"));
        assert!(comic.contains("border:2px solid #1F1A17;"));
        assert!(comic.contains("radial-gradient(rgba(31,26,23,0.085)"));
        assert!(comic.contains("rotate(-1.2deg)"));
        assert!(comic.contains("text-transform:uppercase"));
        assert!(comic.contains("background:#26533B;border-color:#1F1A17;color:#FFFFFF;"));

        for theme in all_themes() {
            if theme.id == ThemeId::SwissNewsprint {
                continue;
            }
            let other = render_home_html(theme, "Google", &cards, &groups, false);
            assert!(
                !other.contains(r#"class="comic-paper""#),
                "unexpected comic-paper class on {:?}",
                theme.id
            );
            assert!(
                !other.contains("box-shadow:4px 4px 0 #1F1A17"),
                "unexpected comic shadow on {:?}",
                theme.id
            );
        }
    }

    #[test]
    fn all_eight_themes_emit_distinct_signature_card_classes_and_css() {
        let cards = sample_cards();
        let groups = vec!["Genel".to_string()];
        let expected: [(ThemeId, &str, &str); 8] = [
            (ThemeId::SwissInk, "theme-swiss-ink", "scaleX(0.24)"),
            (ThemeId::SwissNocturne, "theme-swiss-nocturne", "border-color:#FF4500"),
            (ThemeId::SwissBlueprint, "theme-swiss-blueprint", "rgba(0,71,171,0.16)"),
            (ThemeId::SwissNewsprint, "comic-paper", "box-shadow:4px 4px 0 #1F1A17"),
            (ThemeId::SunsetGlass, "theme-sunset-glass", "rgba(42,20,30,0.88)"),
            (ThemeId::DawnApricotGlass, "theme-dawn-apricot", "rgba(255,250,246,0.92)"),
            (ThemeId::VelvetEspressoGlass, "theme-velvet-espresso", "rgba(34,21,16,0.92)"),
            (ThemeId::DuskSplitGlass, "theme-dusk-split", "rgba(34,21,44,0.88)"),
        ];

        for (id, class_name, marker_css) in expected {
            let html = render_home_html(theme_by_id(id), "Google", &cards, &groups, false);
            assert!(
                html.contains(&format!(r#"<body class="{class_name}">"#)),
                "missing body class {class_name} for {id:?}"
            );
            assert!(
                html.contains(marker_css),
                "missing signature CSS marker {marker_css} for {id:?}"
            );
            assert!(
                html.contains("pointer-events:none;"),
                "decorative pseudo overlay missing pointer-events:none for {id:?}"
            );
            assert!(
                html.contains("var(--anim-scale)"),
                "missing var(--anim-scale) animation scaling for {id:?}"
            );
            // Verify signature CSS is emitted ONLY for the active theme.
            for (other_id, other_class, _) in expected {
                if other_id != id {
                    assert!(
                        !html.contains(&format!(".{other_class} ")),
                        "leaked CSS for {other_class} into {id:?}"
                    );
                }
            }
            // Verify anim-off combines cleanly with every theme class.
            let off_html = render_home_html_with_options(
                theme_by_id(id),
                "Google",
                &cards,
                &groups,
                &[],
                false,
                None,
                AnimationSpeed::Off,
            );
            assert!(
                off_html.contains(&format!(r#"<body class="{class_name} anim-off">"#)),
                "missing combined anim-off body class for {id:?}"
            );
            assert!(off_html.contains("body.anim-off *::before,body.anim-off *::after"));
            // Verify card CSS itself does NOT set overflow:hidden (so actions/edit boxes are never clipped).
            let sig_css = render_theme_signature_css(id);
            for rule in sig_css.split('}') {
                if let Some((selector, body)) = rule.split_once('{') {
                    if body.contains("overflow:hidden") {
                        assert!(
                            selector.contains("::before") || selector.contains("::after"),
                            "overflow:hidden must only appear on pseudo layers, got {selector} for {id:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wave3a_home_a11y_monograms_empty_genel_pill_game_mode_and_group_ops() {
        // 1. All 6 MONOGRAM_COLORS pass WCAG AA >= 4.5:1 against #FFFFFF.
        fn rel_lum(hex: &str) -> f64 {
            let h = hex.trim_start_matches('#');
            let r = u8::from_str_radix(&h[0..2], 16).unwrap() as f64 / 255.0;
            let g = u8::from_str_radix(&h[2..4], 16).unwrap() as f64 / 255.0;
            let b = u8::from_str_radix(&h[4..6], 16).unwrap() as f64 / 255.0;
            let lin = |c: f64| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        }
        for color in MONOGRAM_COLORS {
            let ratio = (1.0 + 0.05) / (rel_lum(color) + 0.05);
            assert!(ratio >= 4.5, "monogram {color} contrast {ratio:.2} < 4.5");
        }

        // 2. Empty "Genel" group is NOT rendered in #groupPills, but IS present in #bmGroup.
        let work_only = vec![HomeBookmarkCard {
            url: "https://github.com/".to_string(),
            title: "GitHub".to_string(),
            domain: "github.com".to_string(),
            group_name: "İş".to_string(),
            favicon_data_uri: None,
        }];
        let html = render_home_html_ex(
            theme_by_id(ThemeId::SunsetGlass),
            "kagi.com",
            &work_only,
            &["Genel".to_string(), "İş".to_string()],
            &[],
            false,
            Some("Test hata"),
            HomeRenderOptions {
                animation_speed: AnimationSpeed::Normal,
                game_mode: true,
                hidden_top_sites_count: 3,
                ..HomeRenderOptions::default()
            },
        );
        let pills_block = html
            .split(r#"id="groupPills""#)
            .nth(1)
            .and_then(|s| s.split("</div>").next())
            .unwrap_or("");
        assert!(pills_block.contains(r#"data-group="*""#));
        assert!(pills_block.contains(r#"data-group="İş""#));
        assert!(!pills_block.contains(r#"data-group="Genel""#));
        assert!(html.contains(r#"<option value="Genel">Genel</option>"#));
        assert!(html.contains(r#"class="theme-sunset-glass anim-off game-mode""#));
        assert!(html.contains("backdrop-filter:none!important;"));
        assert!(html.contains(".home-err{color:var(--danger-fg);"));
        assert!(html.contains("select option,select optgroup{background-color:var(--bg-base);color:var(--fg);}"));
        assert!(html.contains("Gizlenenleri Geri Yükle (3)"));
        assert!(html.contains(r#"data-grp-act="rename""#));
        assert!(html.contains(r#"data-grp-act="delete""#));
        assert!(!html.contains("<datalist"));
        assert!(!html.contains("homeSuggestions"));
        assert!(html.contains(r#"id="homeSuggestList""#));
        assert!(html.contains("const HOME_SUGGESTIONS="));
        assert!(html.contains("!yt"));
        assert!(html.contains("@media(hover:none),(pointer:coarse)"));
        assert!(html.contains(".card:not(:has(.edit-box,.move-box)):active"));
        assert!(html.contains("aria-live=\"polite\""));
        assert!(html.contains("anvil_home_collapsed_groups"));

        // 3. New HomeBridgeMessage parsing & validation.
        assert_eq!(
            parse_home_message(r#"{"type":"rename_bookmark_group","old_name":"İş","new_name":"Projeler"}"#),
            Some(HomeBridgeMessage::RenameBookmarkGroup {
                old_name: "İş".to_string(),
                new_name: "Projeler".to_string(),
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"rename_bookmark_group","old_name":"Genel","new_name":"Other"}"#),
            None
        );
        assert_eq!(
            parse_home_message(r#"{"type":"delete_bookmark_group","name":"İş"}"#),
            Some(HomeBridgeMessage::DeleteBookmarkGroup {
                name: "İş".to_string(),
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"delete_bookmark_group","name":"Genel"}"#),
            None
        );
        assert_eq!(
            parse_home_message(r#"{"type":"restore_hidden_top_sites"}"#),
            Some(HomeBridgeMessage::RestoreHiddenTopSites)
        );
        assert_eq!(
            parse_home_message(r#"{"type":"unhide_top_site","url":"https://example.com/"}"#),
            Some(HomeBridgeMessage::UnhideTopSite {
                url: "https://example.com/".to_string(),
            })
        );
    }

    #[test]
    fn wave2b_custom_themed_home_suggest_replaces_native_datalist_across_all_eight_themes() {
        let cards = sample_cards();
        let top_sites = vec![HomeTopSite {
            title: "Rust Lang".to_string(),
            url: "https://www.rust-lang.org/".to_string(),
            favicon_data_uri: None,
        }];
        let groups = vec!["Genel".to_string(), "Geliştirme".to_string()];

        for theme in all_themes() {
            let html =
                render_home_html_with_top_sites(theme, "Google", &cards, &groups, &top_sites, false);
            assert!(!html.contains("<datalist"), "native <datalist must be removed for {:?}", theme.id);
            assert!(!html.contains(r#"list="homeSuggestions""#));
            assert!(html.contains(r#"id="searchInput" type="text" autocomplete="off""#));
            assert!(html.contains(r#"<div class="home-suggest" id="homeSuggestList" role="listbox" hidden></div>"#));
            assert!(html.contains("const HOME_SUGGESTIONS="));
            assert!(html.contains("https://github.com/"));
            assert!(html.contains("https://www.rust-lang.org/"));
            assert!(html.contains("--pop-bg:"));
            assert!(html.contains(".home-suggest{"));
            assert!(html.contains(".home-suggest-item:hover,.home-suggest-item.active{"));
            assert!(!html.contains("innerHTML"));
        }

        let comic = render_home_html_with_top_sites(
            theme_by_id(ThemeId::SwissNewsprint),
            "Google",
            &cards,
            &groups,
            &top_sites,
            false,
        );
        assert!(comic.contains(".comic-paper .home-suggest{background:#FFFDF7;border:2px solid #1F1A17;border-radius:4px;box-shadow:4px 4px 0 #1F1A17;}"));
        assert!(comic.contains(".comic-paper .home-suggest-item:hover,.comic-paper .home-suggest-item.active{background:#26533B;border-color:#1F1A17;color:#FFFFFF;}"));
    }

    #[test]
    fn wave2_recovery_banner_and_first_run_welcome_card_render_safely_and_parse_messages() {
        let cards = sample_cards();
        let groups = vec!["Genel".to_string()];

        for theme in all_themes() {
            let html = render_home_html_ex(
                theme,
                "Google",
                &cards,
                &groups,
                &[],
                false,
                None,
                HomeRenderOptions {
                    recoverable_tab_count: 5,
                    onboarding_completed: false,
                    is_default_browser: false,
                    ..HomeRenderOptions::default()
                },
            );
            assert!(html.contains(r#"id="recoveryBanner""#));
            assert!(html.contains("Önceki oturum beklenmedik şekilde kapandı (5 sekme)"));
            assert!(html.contains(r#"id="restoreSessionBtn""#));
            assert!(html.contains(r#"id="welcomeCard""#));
            assert!(html.contains("Chrome / Firefox'tan Tek Tıkla Aktar"));
            assert!(html.contains("8 Temadan Birini Seç"));
            assert!(html.contains("Varsayılan Tarayıcı Yap"));
            assert!(html.contains(r#"id="dismissOnboardingBtn""#));
            assert!(!html.contains("innerHTML"));
        }

        // Private mode suppresses both recovery banner and onboarding card.
        let priv_html = render_home_html_ex(
            theme_by_id(ThemeId::SunsetGlass),
            "Google",
            &cards,
            &groups,
            &[],
            true,
            None,
            HomeRenderOptions {
                recoverable_tab_count: 4,
                onboarding_completed: false,
                is_default_browser: false,
                ..HomeRenderOptions::default()
            },
        );
        assert!(!priv_html.contains(r#"id="recoveryBanner""#));
        assert!(!priv_html.contains(r#"id="welcomeCard""#));

        assert_eq!(
            parse_home_message(r#"{"type":"restore_unclean_session"}"#),
            Some(HomeBridgeMessage::RestoreUncleanSession)
        );
        assert_eq!(
            parse_home_message(r#"{"type":"dismiss_unclean_session"}"#),
            Some(HomeBridgeMessage::DismissUncleanSession)
        );
        assert_eq!(
            parse_home_message(r#"{"type":"dismiss_onboarding"}"#),
            Some(HomeBridgeMessage::DismissOnboarding)
        );
        assert_eq!(
            parse_home_message(r#"{"type":"import_chrome_all"}"#),
            Some(HomeBridgeMessage::ImportChromeAll)
        );
        assert_eq!(
            parse_home_message(r#"{"type":"set_theme","theme_id":"swiss-ink"}"#),
            Some(HomeBridgeMessage::SetTheme {
                theme_id: ThemeId::SwissInk
            })
        );
        assert_eq!(
            parse_home_message(r#"{"type":"open_default_apps_settings"}"#),
            Some(HomeBridgeMessage::OpenDefaultAppsSettings)
        );
    }
}
