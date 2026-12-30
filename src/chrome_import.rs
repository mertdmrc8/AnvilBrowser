use std::path::PathBuf;

use serde_json::Value;

use crate::storage::{fold_tr_unicode, Bookmark, DEFAULT_BOOKMARK_GROUP};

const MAX_IMPORTED_BOOKMARKS: usize = 20_000;
const MAX_JSON_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub url: String,
    pub title: String,
    pub group_name: String,
}

/// Parses Chrome / Edge / Firefox Netscape HTML bookmark exports into flat
/// [`ImportedBookmark`] entries while preserving folder names as `group_name`.
/// Root/boilerplate folders map to `"Genel"`, only `http://` and `https://` URLs
/// are accepted, HTML entities are decoded, and output is capped at 20,000 items.
pub fn parse_netscape_bookmarks_html(html: &str) -> Vec<ImportedBookmark> {
    let input = html.strip_prefix('\u{feff}').unwrap_or(html);
    let mut out = Vec::new();
    let mut folder_stack: Vec<Option<String>> = Vec::new();
    let mut pending_folder: Option<String> = None;

    let bytes = input.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() && out.len() < MAX_IMPORTED_BOOKMARKS {
        let Some(rel_lt) = input[pos..].find('<') else {
            break;
        };
        let tag_start = pos + rel_lt;
        if tag_start + 1 >= bytes.len() {
            break;
        }

        // Skip HTML comments cleanly so commented-out tags are ignored.
        if input[tag_start..].starts_with("<!--") {
            if let Some(end_rel) = input[tag_start + 4..].find("-->") {
                pos = tag_start + 4 + end_rel + 3;
                continue;
            }
            break;
        }

        let after_lt = &input[tag_start + 1..];
        let is_closing = after_lt.starts_with('/');
        let name_start = if is_closing {
            tag_start + 2
        } else {
            tag_start + 1
        };
        let name_end = input[name_start..]
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
            .map(|r| name_start + r)
            .unwrap_or(bytes.len());
        let tag_name = &input[name_start..name_end];

        let Some(gt_rel) = find_tag_close(&input[name_end..]) else {
            break;
        };
        let tag_end = name_end + gt_rel;
        let attrs = &input[name_end..tag_end];
        let next_pos = tag_end + 1;

        if is_closing {
            if tag_name.eq_ignore_ascii_case("dl") {
                folder_stack.pop();
            }
            pos = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("dl") {
            let entry = pending_folder
                .take()
                .filter(|name| !is_boilerplate_folder(name));
            folder_stack.push(entry);
            pos = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("h3") {
            let (inner, after_close) = read_until_closing_tag(input, next_pos, "h3");
            let decoded = decode_html_entities(inner).trim().to_string();
            pending_folder = if decoded.is_empty() {
                None
            } else {
                Some(decoded)
            };
            pos = after_close;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("a") {
            let (inner, after_close) = read_until_closing_tag(input, next_pos, "a");
            if let Some(raw_href) = extract_html_attr(attrs, "href") {
                let decoded_url = decode_html_entities(raw_href).trim().to_string();
                if is_http_or_https(&decoded_url) {
                    let decoded_title = decode_html_entities(inner).trim().to_string();
                    let title = if decoded_title.is_empty() {
                        decoded_url.clone()
                    } else {
                        decoded_title
                    };
                    let group_name = folder_stack
                        .iter()
                        .rev()
                        .flatten()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| DEFAULT_BOOKMARK_GROUP.to_string());
                    out.push(ImportedBookmark {
                        url: decoded_url,
                        title,
                        group_name,
                    });
                }
            }
            pos = after_close;
            continue;
        }

        pos = next_pos;
    }

    out
}

/// Parses Chrome / Edge native `Bookmarks` JSON (`roots.bookmark_bar`, `roots.other`,
/// `roots.synced`) recursively into flat [`ImportedBookmark`] entries.
pub fn parse_chrome_bookmarks_json(json: &str) -> Result<Vec<ImportedBookmark>, String> {
    let stripped = json.strip_prefix('\u{feff}').unwrap_or(json);
    let root: Value = serde_json::from_str(stripped)
        .map_err(|err| format!("Bookmarks JSON ayrıştırılamadı: {err}"))?;
    let Some(roots) = root.get("roots").and_then(Value::as_object) else {
        return Err("Bookmarks JSON dosyasında 'roots' alanı bulunamadı.".to_string());
    };

    let mut out = Vec::new();
    for key in ["bookmark_bar", "other", "synced"] {
        if let Some(branch) = roots.get(key) {
            walk_chrome_bookmark_node(branch, None, 0, &mut out);
        }
        if out.len() >= MAX_IMPORTED_BOOKMARKS {
            break;
        }
    }
    Ok(out)
}

fn walk_chrome_bookmark_node(
    node: &Value,
    current_group: Option<&str>,
    depth: usize,
    out: &mut Vec<ImportedBookmark>,
) {
    if depth > MAX_JSON_DEPTH || out.len() >= MAX_IMPORTED_BOOKMARKS {
        return;
    }
    let Some(obj) = node.as_object() else {
        return;
    };
    let node_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    match node_type {
        "url" => {
            let Some(raw_url) = obj.get("url").and_then(Value::as_str).map(str::trim) else {
                return;
            };
            if !is_http_or_https(raw_url) {
                return;
            }
            let raw_title = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let title = if raw_title.is_empty() {
                raw_url.to_string()
            } else {
                raw_title.to_string()
            };
            let group_name = current_group
                .unwrap_or(DEFAULT_BOOKMARK_GROUP)
                .to_string();
            out.push(ImportedBookmark {
                url: raw_url.to_string(),
                title,
                group_name,
            });
        }
        "folder" => {
            let folder_name = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let next_group = if depth == 0 || is_boilerplate_folder(folder_name) {
                current_group
            } else {
                Some(folder_name)
            };
            if let Some(children) = obj.get("children").and_then(Value::as_array) {
                for child in children {
                    walk_chrome_bookmark_node(child, next_group, depth + 1, out);
                    if out.len() >= MAX_IMPORTED_BOOKMARKS {
                        break;
                    }
                }
            }
        }
        _ => {
            if let Some(children) = obj.get("children").and_then(Value::as_array) {
                for child in children {
                    walk_chrome_bookmark_node(child, current_group, depth + 1, out);
                    if out.len() >= MAX_IMPORTED_BOOKMARKS {
                        break;
                    }
                }
            }
        }
    }
}

/// Scans standard Chrome and Edge profile directories under `%LOCALAPPDATA%`
/// (`Default`, `Profile 1`, ..., any `Profile *`) and returns the most recently
/// modified `Bookmarks` file path.
pub fn detect_chrome_bookmarks_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())?;
    detect_chrome_bookmarks_in_base(&PathBuf::from(base))
}

fn detect_chrome_bookmarks_in_base(local_app_data: &std::path::Path) -> Option<PathBuf> {
    let user_data_dirs = [
        local_app_data.join("Google").join("Chrome").join("User Data"),
        local_app_data.join("Microsoft").join("Edge").join("User Data"),
    ];
    let mut best: Option<(Option<std::time::SystemTime>, PathBuf)> = None;
    for ud in user_data_dirs {
        let Ok(entries) = std::fs::read_dir(&ud) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();
            let is_profile = name.eq_ignore_ascii_case("Default")
                || name
                    .strip_prefix("Profile ")
                    .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
            if !is_profile {
                continue;
            }
            let path = entry.path().join("Bookmarks");
            if !path.is_file() {
                continue;
            }
            let mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            let replace = match &best {
                None => true,
                Some((best_mtime, _)) => match (mtime, *best_mtime) {
                    (Some(cur), Some(prev)) => cur > prev,
                    (Some(_), None) => true,
                    _ => false,
                },
            };
            if replace {
                best = Some((mtime, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

/// Exports grouped bookmarks in standard Netscape Bookmark HTML format, properly
/// HTML-escaped and round-trippable by [`parse_netscape_bookmarks_html`].
pub fn export_netscape_bookmarks_html(bookmarks: &[Bookmark]) -> String {
    let mut root_items: Vec<&Bookmark> = Vec::new();
    let mut groups: Vec<(String, Vec<&Bookmark>)> = Vec::new();

    for bm in bookmarks {
        let group = bm.group_name.trim();
        if group.is_empty() || group == DEFAULT_BOOKMARK_GROUP || is_boilerplate_folder(group) {
            root_items.push(bm);
        } else if let Some((_, items)) = groups.iter_mut().find(|(name, _)| name == group) {
            items.push(bm);
        } else {
            groups.push((group.to_string(), vec![bm]));
        }
    }

    let mut out = String::new();
    out.push_str("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n");
    out.push_str("<!-- This is an automatically generated file.\n");
    out.push_str("     It will be read and overwritten.\n");
    out.push_str("     DO NOT EDIT! -->\n");
    out.push_str("<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n");
    out.push_str("<TITLE>Bookmarks</TITLE>\n");
    out.push_str("<H1>Bookmarks</H1>\n");
    out.push_str("<DL><p>\n");

    for bm in root_items {
        let add_date = (bm.created_ms.max(0)) / 1000;
        out.push_str(&format!(
            "    <DT><A HREF=\"{}\" ADD_DATE=\"{add_date}\">{}</A>\n",
            escape_html(&bm.url),
            escape_html(&bm.title),
        ));
    }

    for (group_name, items) in groups {
        out.push_str(&format!(
            "    <DT><H3>{}</H3>\n    <DL><p>\n",
            escape_html(&group_name),
        ));
        for bm in items {
            let add_date = (bm.created_ms.max(0)) / 1000;
            out.push_str(&format!(
                "        <DT><A HREF=\"{}\" ADD_DATE=\"{add_date}\">{}</A>\n",
                escape_html(&bm.url),
                escape_html(&bm.title),
            ));
        }
        out.push_str("    </DL><p>\n");
    }

    out.push_str("</DL><p>\n");
    out
}

fn is_boilerplate_folder(raw: &str) -> bool {
    let folded = fold_tr_unicode(raw.trim());
    matches!(
        folded.as_str(),
        "" | "bookmarks bar"
            | "bookmark bar"
            | "bookmarks"
            | "bookmarks menu"
            | "other bookmarks"
            | "mobile bookmarks"
            | "synced bookmarks"
            | "unsorted bookmarks"
            | "favorites bar"
            | "other favorites"
            | "yer işaretleri çubuğu"
            | "yer imleri çubuğu"
            | "yer işaretleri"
            | "yer imleri"
            | "diğer yer işaretleri"
            | "diğer yer imleri"
            | "mobil yer işaretleri"
            | "mobil yer imleri"
            | "sık kullanılanlar çubuğu"
            | "diğer sık kullanılanlar"
    )
}

fn is_http_or_https(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    url::Url::parse(trimmed).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https") && u.host_str().is_some()
    })
}

fn find_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, b) in s.bytes().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'>' => return Some(i),
            _ => {}
        }
    }
    None
}

fn read_until_closing_tag<'a>(input: &'a str, start: usize, tag_name: &str) -> (&'a str, usize) {
    let mut pos = start;
    while pos < input.len() {
        let Some(rel_lt) = input[pos..].find('<') else {
            return (&input[start..], input.len());
        };
        let lt = pos + rel_lt;
        if input[lt..].starts_with("</") {
            let name_start = lt + 2;
            let name_end = input[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || c == '>')
                .map(|r| name_start + r)
                .unwrap_or(input.len());
            let close_name = &input[name_start..name_end];
            if close_name.eq_ignore_ascii_case(tag_name) {
                let after = input[name_end..]
                    .find('>')
                    .map(|r| name_end + r + 1)
                    .unwrap_or(input.len());
                return (&input[start..lt], after);
            }
            if close_name.eq_ignore_ascii_case("dl") {
                return (&input[start..lt], lt);
            }
        } else {
            let name_start = lt + 1;
            let name_end = input[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
                .map(|r| name_start + r)
                .unwrap_or(input.len());
            let next_tag = &input[name_start..name_end];
            if ["dt", "dl", "a", "h3", "p"]
                .iter()
                .any(|&b| next_tag.eq_ignore_ascii_case(b))
            {
                return (&input[start..lt], lt);
            }
        }
        pos = lt + 1;
    }
    (&input[start..], input.len())
}

fn extract_html_attr<'a>(attrs: &'a str, target_name: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &attrs[name_start..i];
        if name.is_empty() {
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let slice = &attrs[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            slice
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[val_start..i]
        };

        if name.eq_ignore_ascii_case(target_name) {
            return Some(value);
        }
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        if let Some(semi) = after_amp.find(';').filter(|&idx| idx <= 12) {
            let entity = &after_amp[..semi];
            if let Some(decoded) = resolve_entity(entity) {
                out.push_str(decoded);
                rest = &after_amp[semi + 1..];
                continue;
            }
            if let Some(ch) = resolve_numeric_entity(entity) {
                out.push(ch);
                rest = &after_amp[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn resolve_entity(entity: &str) -> Option<&'static str> {
    match entity {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        _ => None,
    }
}

fn resolve_numeric_entity(entity: &str) -> Option<char> {
    let num = entity.strip_prefix('#')?;
    let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        num.parse::<u32>().ok()?
    };
    char::from_u32(code)
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netscape_html_with_nested_folders_entities_and_scheme_filter() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<DL><p>
    <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Yer İşaretleri Çubuğu</H3>
    <DL><p>
        <DT><A HREF="https://example.com/?a=1&amp;b=2">Root &lt;Site&gt; &quot;Test&quot; &#39;1&#39; &#x27;2&#x27;</A>
        <DT><A HREF="javascript:alert(1)">Evil JS</A>
        <DT><A HREF="data:text/html,hi">Evil Data</A>
        <DT><A HREF="chrome://settings">Chrome Internal</A>
        <DT><H3>Geliştirme</H3>
        <DL><p>
            <DT><A HREF="https://doc.rust-lang.org/">Rust Kitabı</A>
            <DT><H3>Araçlar</H3>
            <DL><p>
                <DT><A HREF="http://localhost:3000/app">Local Dev</A>
            </DL><p>
        </DL><p>
    </DL><p>
    <DT><H3>Other bookmarks</H3>
    <DL><p>
        <DT><A HREF="https://www.wikipedia.org/">Vikipedi</A>
    </DL><p>
</DL><p>"#;

        let items = parse_netscape_bookmarks_html(html);
        assert_eq!(items.len(), 4);

        assert_eq!(items[0].url, "https://example.com/?a=1&b=2");
        assert_eq!(items[0].title, "Root <Site> \"Test\" '1' '2'");
        assert_eq!(items[0].group_name, "Genel");

        assert_eq!(items[1].url, "https://doc.rust-lang.org/");
        assert_eq!(items[1].title, "Rust Kitabı");
        assert_eq!(items[1].group_name, "Geliştirme");

        assert_eq!(items[2].url, "http://localhost:3000/app");
        assert_eq!(items[2].title, "Local Dev");
        assert_eq!(items[2].group_name, "Araçlar");

        assert_eq!(items[3].url, "https://www.wikipedia.org/");
        assert_eq!(items[3].title, "Vikipedi");
        assert_eq!(items[3].group_name, "Genel");
    }

    #[test]
    fn parses_chrome_bookmarks_json_recursively_and_rejects_bad_schemes() {
        let json = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Google", "url": "https://www.google.com/" },
                        { "type": "url", "name": "Bad", "url": "javascript:void(0)" },
                        {
                            "type": "folder",
                            "name": "Video / Flow",
                            "children": [
                                { "type": "url", "name": "Flow", "url": "https://labs.google/fx/tools/flow" },
                                {
                                    "type": "folder",
                                    "name": "Eğitim",
                                    "children": [
                                        { "type": "url", "name": "", "url": "https://example.edu/course" }
                                    ]
                                }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "name": "Diğer yer işaretleri",
                    "children": [
                        { "type": "url", "name": "Haber", "url": "http://haber.example.tr/" }
                    ]
                },
                "synced": {
                    "type": "folder",
                    "name": "Mobile bookmarks",
                    "children": [
                        { "type": "url", "name": "File", "url": "file:///C:/secret.txt" },
                        { "type": "url", "name": "Docs", "url": "https://docs.rs/" }
                    ]
                }
            }
        }"#;

        let items = parse_chrome_bookmarks_json(json).expect("JSON should parse");
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].group_name, "Genel");
        assert_eq!(items[0].url, "https://www.google.com/");
        assert_eq!(items[1].group_name, "Video / Flow");
        assert_eq!(items[2].group_name, "Eğitim");
        assert_eq!(items[2].title, "https://example.edu/course");
        assert_eq!(items[3].group_name, "Genel");
        assert_eq!(items[4].group_name, "Genel");

        assert!(parse_chrome_bookmarks_json("{invalid").is_err());
        assert!(parse_chrome_bookmarks_json("{}").is_err());
    }

    #[test]
    fn html_export_and_import_roundtrip_and_cap_enforced() {
        let bookmarks = vec![
            Bookmark {
                id: 1,
                url: "https://example.com/?x=1&y=2".to_string(),
                title: "A <B> & \"C\" 'D'".to_string(),
                group_name: "Genel".to_string(),
                created_ms: 1_700_000_000_000,
            },
            Bookmark {
                id: 2,
                url: "https://rust-lang.org/".to_string(),
                title: "Rust".to_string(),
                group_name: "Kod & Araçlar".to_string(),
                created_ms: 1_700_000_001_000,
            },
            Bookmark {
                id: 3,
                url: "https://docs.rs/".to_string(),
                title: "Docs.rs".to_string(),
                group_name: "Kod & Araçlar".to_string(),
                created_ms: 1_700_000_002_000,
            },
        ];

        let html = export_netscape_bookmarks_html(&bookmarks);
        assert!(html.contains("&amp;y=2"));
        assert!(!html.contains("A <B>"));
        let imported = parse_netscape_bookmarks_html(&html);
        assert_eq!(imported.len(), 3);
        for (orig, imp) in bookmarks.iter().zip(imported.iter()) {
            assert_eq!(imp.url, orig.url);
            assert_eq!(imp.title, orig.title);
            assert_eq!(imp.group_name, orig.group_name);
        }

        // Verify double-encoded entities are decoded only once.
        let tricky = r#"<DL><p><DT><A HREF="https://example.com/?q=&amp;lt;">&amp;lt;tag&amp;gt;</A></DL>"#;
        let parsed_tricky = parse_netscape_bookmarks_html(tricky);
        assert_eq!(parsed_tricky[0].url, "https://example.com/?q=&lt;");
        assert_eq!(parsed_tricky[0].title, "&lt;tag&gt;");

        // Verify 20,000 item cap.
        let mut big_html = String::from("<DL><p>\n");
        for i in 0..20_050 {
            big_html.push_str(&format!(
                "<DT><A HREF=\"https://s{i}.example/\">Site {i}</A>\n"
            ));
        }
        big_html.push_str("</DL>");
        assert_eq!(
            parse_netscape_bookmarks_html(&big_html).len(),
            MAX_IMPORTED_BOOKMARKS
        );
    }

    #[test]
    fn malformed_stray_slash_and_unclosed_anchor_do_not_hang_or_swallow_items() {
        let html = r#"<DL><p>
            <DT><A / HREF="https://first.example/">First Unclosed
            <DT><A = HREF="https://second.example/">Second</A>
            <DT><H3>Klasör
            <DL><p>
                <DT><A HREF="https://third.example/">Third
            </DL>
        </DL>"#;
        let parsed = parse_netscape_bookmarks_html(html);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].url, "https://first.example/");
        assert_eq!(parsed[0].title, "First Unclosed");
        assert_eq!(parsed[1].url, "https://second.example/");
        assert_eq!(parsed[1].title, "Second");
        assert_eq!(parsed[2].url, "https://third.example/");
        assert_eq!(parsed[2].title, "Third");
        assert_eq!(parsed[2].group_name, "Klasör");
    }

    #[test]
    fn detect_chrome_bookmarks_in_base_picks_most_recently_modified_profile() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_detect_{}_{nanos}",
            std::process::id()
        ));
        let default_dir = root.join("Google").join("Chrome").join("User Data").join("Default");
        let profile2_dir = root.join("Google").join("Chrome").join("User Data").join("Profile 2");
        let edge_dir = root.join("Microsoft").join("Edge").join("User Data").join("Profile 1");
        std::fs::create_dir_all(&default_dir).unwrap();
        std::fs::create_dir_all(&profile2_dir).unwrap();
        std::fs::create_dir_all(&edge_dir).unwrap();

        let p_def = default_dir.join("Bookmarks");
        let p_two = profile2_dir.join("Bookmarks");
        let p_edge = edge_dir.join("Bookmarks");
        std::fs::write(&p_def, "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p_two, "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p_edge, "{}").unwrap();

        assert_eq!(detect_chrome_bookmarks_in_base(&root), Some(p_edge));
        let _ = std::fs::remove_dir_all(&root);
    }
}
