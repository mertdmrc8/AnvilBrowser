use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection};

use crate::passwords::{self, ImportedCredential, SavedPasswordRecord};

pub const DEFAULT_BOOKMARK_GROUP: &str = "Genel";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visited_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub group_name: String,
    pub created_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadEntry {
    pub id: i64,
    pub url: String,
    pub filename: String,
    pub dest_path: String,
    pub status: String,
    pub created_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteKind {
    Bookmark,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutocompleteItem {
    pub kind: AutocompleteKind,
    pub url: String,
    pub title: String,
}

pub struct BrowserDb {
    conn: Connection,
}

impl BrowserDb {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|_| rusqlite::Error::InvalidPath(parent.to_path_buf()))?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        Self::init_with_conn(conn)
    }

    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::init_with_conn(conn)
    }

    fn init_with_conn(conn: Connection) -> Result<Self, rusqlite::Error> {
        conn.create_scalar_function(
            "anvil_contains",
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let Some(haystack) = ctx.get::<Option<String>>(0)? else {
                    return Ok(false);
                };
                let Some(needle) = ctx.get::<Option<String>>(1)? else {
                    return Ok(false);
                };
                if needle.is_empty() {
                    return Ok(true);
                }
                Ok(fold_tr_unicode(&haystack).contains(&fold_tr_unicode(&needle)))
            },
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                visit_count INTEGER NOT NULL DEFAULT 1,
                last_visited_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_history_last_visited
                ON history(last_visited_ms DESC);

            CREATE TABLE IF NOT EXISTS bookmarks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT 'Genel',
                created_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_bookmarks_created
                ON bookmarks(created_ms DESC);

            CREATE TABLE IF NOT EXISTS downloads (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                url TEXT NOT NULL,
                filename TEXT NOT NULL,
                dest_path TEXT NOT NULL,
                status TEXT NOT NULL,
                created_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_downloads_created
                ON downloads(created_ms DESC);

            CREATE TABLE IF NOT EXISTS saved_passwords (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                site_name TEXT NOT NULL,
                url TEXT NOT NULL,
                host TEXT NOT NULL,
                username TEXT NOT NULL,
                password_blob BLOB NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(host, username)
            );
            CREATE INDEX IF NOT EXISTS idx_saved_passwords_host
                ON saved_passwords(host);",
        )?;
        ensure_bookmarks_group_column(&conn)?;
        Ok(Self { conn })
    }

    pub fn add_history(&self, url: &str, title: &str, now_ms: i64) -> Result<(), rusqlite::Error> {
        let normalized_title = if title.trim().is_empty() { "" } else { title };
        self.conn.execute(
            "INSERT INTO history (url, title, visit_count, last_visited_ms)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(url) DO UPDATE SET
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE history.title END,
                visit_count = history.visit_count + 1,
                last_visited_ms = excluded.last_visited_ms",
            params![url, normalized_title, now_ms],
        )?;
        Ok(())
    }

    pub fn search_history(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let needle = query.trim();
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, visit_count, last_visited_ms
             FROM history
             WHERE anvil_contains(url, ?1) OR anvil_contains(title, ?1)
             ORDER BY last_visited_ms DESC, visit_count DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![needle, clamp_limit(limit)], |row| {
            Ok(HistoryEntry {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                visit_count: row.get(3)?,
                last_visited_ms: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn clear_history(&self) -> Result<(), rusqlite::Error> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn add_bookmark(&self, url: &str, title: &str, now_ms: i64) -> Result<(), rusqlite::Error> {
        self.add_bookmark_in_group(url, title, DEFAULT_BOOKMARK_GROUP, now_ms)
    }

    pub fn add_bookmark_in_group(
        &self,
        url: &str,
        title: &str,
        group_name: &str,
        now_ms: i64,
    ) -> Result<(), rusqlite::Error> {
        let group = normalize_bookmark_group(group_name);
        self.conn.execute(
            "INSERT INTO bookmarks (url, title, group_name, created_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                group_name = excluded.group_name,
                created_ms = excluded.created_ms",
            params![url, title, group, now_ms],
        )?;
        Ok(())
    }

    pub fn update_bookmark_group(
        &self,
        url: &str,
        group_name: &str,
    ) -> Result<bool, rusqlite::Error> {
        let group = normalize_bookmark_group(group_name);
        let updated = self.conn.execute(
            "UPDATE bookmarks SET group_name = ?1 WHERE url = ?2",
            params![group, url],
        )?;
        Ok(updated > 0)
    }

    pub fn list_bookmark_groups(&self) -> Result<Vec<String>, rusqlite::Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT group_name FROM bookmarks")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut unique = BTreeSet::new();
        for row in rows {
            let group = normalize_bookmark_group(&row?);
            if group != DEFAULT_BOOKMARK_GROUP {
                unique.insert(group);
            }
        }
        let mut others: Vec<String> = unique.into_iter().collect();
        others.sort_by(|a, b| tr_sort_key(a).cmp(&tr_sort_key(b)).then_with(|| a.cmp(b)));

        let mut groups = Vec::with_capacity(others.len() + 1);
        groups.push(DEFAULT_BOOKMARK_GROUP.to_string());
        groups.extend(others);
        Ok(groups)
    }

    pub fn remove_bookmark(&self, url: &str) -> Result<bool, rusqlite::Error> {
        let deleted = self
            .conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", params![url])?;
        Ok(deleted > 0)
    }

    pub fn list_bookmarks(&self) -> Result<Vec<Bookmark>, rusqlite::Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, group_name, created_ms
             FROM bookmarks
             ORDER BY created_ms DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                group_name: row.get(3)?,
                created_ms: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool, rusqlite::Error> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM bookmarks WHERE url = ?1)",
            params![url],
            |row| row.get(0),
        )
    }

    pub fn record_download(
        &self,
        url: &str,
        filename: &str,
        dest_path: &str,
        status: &str,
        now_ms: i64,
    ) -> Result<i64, rusqlite::Error> {
        self.conn.execute(
            "INSERT INTO downloads (url, filename, dest_path, status, created_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![url, filename, dest_path, status, now_ms],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_download_status(&self, id: i64, status: &str) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "UPDATE downloads SET status = ?1 WHERE id = ?2",
            params![status, id],
        )?;
        Ok(())
    }

    pub fn list_downloads(&self, limit: usize) -> Result<Vec<DownloadEntry>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, url, filename, dest_path, status, created_ms
             FROM downloads
             ORDER BY created_ms DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![clamp_limit(limit)], |row| {
            Ok(DownloadEntry {
                id: row.get(0)?,
                url: row.get(1)?,
                filename: row.get(2)?,
                dest_path: row.get(3)?,
                status: row.get(4)?,
                created_ms: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn autocomplete(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<AutocompleteItem>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let needle = query.trim();
        let mut results = Vec::with_capacity(limit.min(64));
        let mut seen = HashSet::new();

        {
            let mut bm_stmt = self.conn.prepare(
                "SELECT url, title
                 FROM bookmarks
                 WHERE anvil_contains(url, ?1) OR anvil_contains(title, ?1)
                 ORDER BY created_ms DESC, id DESC
                 LIMIT ?2",
            )?;
            let bm_rows = bm_stmt.query_map(params![needle, clamp_limit(limit)], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in bm_rows {
                let (url, title) = row?;
                if seen.insert(url.clone()) {
                    results.push(AutocompleteItem {
                        kind: AutocompleteKind::Bookmark,
                        url,
                        title,
                    });
                }
            }
        }

        if results.len() < limit {
            let fetch_limit = limit.saturating_add(seen.len());
            let mut hist_stmt = self.conn.prepare(
                "SELECT url, title
                 FROM history
                 WHERE anvil_contains(url, ?1) OR anvil_contains(title, ?1)
                 ORDER BY visit_count DESC, last_visited_ms DESC, id DESC
                 LIMIT ?2",
            )?;
            let hist_rows =
                hist_stmt.query_map(params![needle, clamp_limit(fetch_limit)], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
            for row in hist_rows {
                if results.len() >= limit {
                    break;
                }
                let (url, title) = row?;
                if seen.insert(url.clone()) {
                    results.push(AutocompleteItem {
                        kind: AutocompleteKind::History,
                        url,
                        title,
                    });
                }
            }
        }

        Ok(results)
    }

    pub fn import_credentials(
        &self,
        creds: &[ImportedCredential],
        now_ms: i64,
    ) -> Result<(usize, usize), String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| format!("Veritabanı işlemi başlatılamadı: {err}"))?;
        let mut inserted = 0usize;
        let mut updated = 0usize;

        for cred in creds {
            let Some(host) = passwords::normalize_credential_host(&cred.url)
                .or_else(|| passwords::normalize_credential_host(&cred.host))
            else {
                continue;
            };
            if cred.url.trim().is_empty() || cred.password.is_empty() {
                continue;
            }
            let blob = passwords::encrypt_password(&cred.password)?;
            let existed: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM saved_passwords WHERE host = ?1 AND username = ?2)",
                    params![host, cred.username],
                    |row| row.get(0),
                )
                .map_err(|err| format!("Mevcut parola kontrol edilemedi: {err}"))?;
            let site_name = if cred.site_name.trim().is_empty() {
                host.as_str()
            } else {
                cred.site_name.trim()
            };
            tx.execute(
                "INSERT INTO saved_passwords (site_name, url, host, username, password_blob, note, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                 ON CONFLICT(host, username) DO UPDATE SET
                    site_name = excluded.site_name,
                    url = excluded.url,
                    password_blob = excluded.password_blob,
                    note = excluded.note,
                    updated_at = excluded.updated_at",
                params![site_name, cred.url.trim(), host, cred.username, blob, cred.note, now_ms],
            )
            .map_err(|err| format!("Parola kaydedilemedi: {err}"))?;
            if existed {
                updated += 1;
            } else {
                inserted += 1;
            }
        }

        tx.commit()
            .map_err(|err| format!("Parola işlemi onaylanamadı: {err}"))?;
        Ok((inserted, updated))
    }

    pub fn find_passwords_for_url(
        &self,
        page_url: &str,
    ) -> Result<Vec<SavedPasswordRecord>, rusqlite::Error> {
        let Some(host) = passwords::normalize_credential_host(page_url) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT id, site_name, url, host, username, password_blob, note, updated_at
             FROM saved_passwords
             WHERE host = ?1
             ORDER BY updated_at DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![host], map_saved_password_row)?;
        let mut out = Vec::new();
        for row in rows {
            let rec = row?;
            if credential_matches_page_url(&rec.url, page_url) {
                out.push(rec);
            }
        }
        Ok(out)
    }

    pub fn list_passwords(&self, limit: usize) -> Result<Vec<SavedPasswordRecord>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, site_name, url, host, username, password_blob, note, updated_at
             FROM saved_passwords
             ORDER BY updated_at DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![clamp_limit(limit)], map_saved_password_row)?;
        rows.collect()
    }

    pub fn count_passwords(&self) -> Result<usize, rusqlite::Error> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM saved_passwords", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn delete_password(&self, id: i64) -> Result<bool, rusqlite::Error> {
        let deleted = self
            .conn
            .execute("DELETE FROM saved_passwords WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    pub fn clear_passwords(&self) -> Result<usize, rusqlite::Error> {
        self.conn.execute("DELETE FROM saved_passwords", [])
    }
}

fn parse_http_url(raw: &str) -> Option<url::Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = if trimmed.contains("://") {
        url::Url::parse(trimmed).ok()?
    } else {
        url::Url::parse(&format!("https://{trimmed}")).ok()?
    };
    matches!(parsed.scheme(), "http" | "https").then_some(parsed)
}

fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim_end_matches('.').to_ascii_lowercase();
    if trimmed == "localhost" {
        return true;
    }
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&trimmed);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

fn credential_matches_page_url(stored_url: &str, page_url: &str) -> bool {
    let (Some(stored), Some(page)) = (parse_http_url(stored_url), parse_http_url(page_url)) else {
        return false;
    };
    // Prevent HTTPS -> HTTP credential downgrade.
    if stored.scheme() == "https" && page.scheme() == "http" {
        return false;
    }
    // Enforce port isolation for loopback development hosts when ports differ.
    if let (Some(sh), Some(ph)) = (stored.host_str(), page.host_str()) {
        if is_loopback_host(sh)
            && is_loopback_host(ph)
            && stored.port_or_known_default() != page.port_or_known_default()
        {
            return false;
        }
    }
    true
}

fn map_saved_password_row(row: &rusqlite::Row<'_>) -> Result<SavedPasswordRecord, rusqlite::Error> {
    Ok(SavedPasswordRecord {
        id: row.get(0)?,
        site_name: row.get(1)?,
        url: row.get(2)?,
        host: row.get(3)?,
        username: row.get(4)?,
        password_blob: row.get(5)?,
        note: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn ensure_bookmarks_group_column(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare("PRAGMA table_info(bookmarks)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !columns.iter().any(|col| col == "group_name") {
        conn.execute(
            "ALTER TABLE bookmarks ADD COLUMN group_name TEXT NOT NULL DEFAULT 'Genel'",
            [],
        )?;
    }
    Ok(())
}

fn normalize_bookmark_group(group_name: &str) -> String {
    let trimmed = group_name.trim();
    if trimmed.is_empty() {
        DEFAULT_BOOKMARK_GROUP.to_string()
    } else {
        trimmed.to_string()
    }
}

fn tr_sort_key(s: &str) -> Vec<(char, u8)> {
    fold_tr_unicode(s)
        .chars()
        .map(|ch| match ch {
            'ç' => ('c', 1),
            'ğ' => ('g', 1),
            'ı' => ('i', 0),
            'i' => ('i', 1),
            'ö' => ('o', 1),
            'ş' => ('s', 1),
            'ü' => ('u', 1),
            other => (other, 0),
        })
        .collect()
}

fn clamp_limit(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

pub(crate) fn fold_tr_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_was_i = false;
    for ch in s.chars() {
        if ch == '\u{0130}' {
            out.push('i');
            prev_was_i = true;
        } else if ch == '\u{0307}' && prev_was_i {
            prev_was_i = false;
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
                prev_was_i = lc == 'i';
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn bookmarks_crud_works() {
        let db = BrowserDb::open_in_memory().unwrap();
        assert!(!db.is_bookmarked("https://labs.google/").unwrap());

        db.add_bookmark("https://labs.google/", "Google Labs", 1000)
            .unwrap();
        db.add_bookmark("https://rust-lang.org/", "Rust", 2000)
            .unwrap();
        assert!(db.is_bookmarked("https://labs.google/").unwrap());

        let list = db.list_bookmarks().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].url, "https://rust-lang.org/");
        assert_eq!(list[1].url, "https://labs.google/");

        assert!(db.remove_bookmark("https://labs.google/").unwrap());
        assert!(!db.remove_bookmark("https://labs.google/").unwrap());
        assert!(!db.is_bookmarked("https://labs.google/").unwrap());
    }

    #[test]
    fn history_upsert_whitespace_guard_and_wildcard_literals() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_history("https://example.com/100%_test", "Old Title", 100)
            .unwrap();
        db.add_history("https://example.com/100%_test", "Exact Match", 200)
            .unwrap();
        db.add_history("https://example.com/100%_test", "   \t\n ", 250)
            .unwrap();
        db.add_history("https://example.com/1000xtest", "Wildcard Decoy", 300)
            .unwrap();

        let exact = db.search_history("100%_", 10).unwrap();
        assert_eq!(exact.len(), 1);
        assert_eq!(exact[0].url, "https://example.com/100%_test");
        assert_eq!(exact[0].title, "Exact Match");
        assert_eq!(exact[0].visit_count, 3);
        assert_eq!(exact[0].last_visited_ms, 250);

        let all = db.search_history("", 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "https://example.com/1000xtest");
    }

    #[test]
    fn turkish_and_unicode_case_insensitive_search_works() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_history("https://tr.example/seker", "Şekerleme Tarifi", 100)
            .unwrap();
        db.add_history("https://tr.example/ist", "İstanbul Haberleri", 200)
            .unwrap();
        db.add_history("https://tr.example/calisma", "Çalışma Alanı", 300)
            .unwrap();
        db.add_history("https://tr.example/ornek", "Örnek Sayfa", 400)
            .unwrap();
        db.add_history("https://tr.example/INDEX.HTML", "Main Page", 500)
            .unwrap();
        db.add_bookmark("https://tr.example/igdir", "I\u{0307}stanbul ve Iğdır", 600)
            .unwrap();

        assert_eq!(db.search_history("şekerleme", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("istanbul", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("İSTANBUL", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("çalışma", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("örnek", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("index", 10).unwrap().len(), 1);

        let ac = db.autocomplete("istanbul", 10).unwrap();
        assert_eq!(ac.len(), 2);
        assert_eq!(ac[0].kind, AutocompleteKind::Bookmark);
        assert_eq!(ac[1].kind, AutocompleteKind::History);

        assert_eq!(fold_tr_unicode("Iğdır"), "iğdır");
        assert_eq!(fold_tr_unicode("ığdır"), "ığdır");
        assert_eq!(fold_tr_unicode("I\u{0307}stanbul"), "istanbul");
    }

    #[test]
    fn downloads_record_update_and_list() {
        let db = BrowserDb::open_in_memory().unwrap();
        let id1 = db
            .record_download(
                "https://example.com/a.zip",
                "a.zip",
                "C:\\Downloads\\a.zip",
                "in_progress",
                1000,
            )
            .unwrap();
        let id2 = db
            .record_download(
                "https://example.com/b.mp4",
                "b.mp4",
                "C:\\Downloads\\b.mp4",
                "completed",
                2000,
            )
            .unwrap();

        db.update_download_status(id1, "completed").unwrap();

        let items = db.list_downloads(10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, id2);
        assert_eq!(items[1].id, id1);
        assert_eq!(items[1].status, "completed");

        let limited = db.list_downloads(1).unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].id, id2);
    }

    #[test]
    fn autocomplete_ranks_bookmarks_first_dedups_and_handles_max_limit() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_bookmark("https://rust-lang.org/", "Rust Home", 100)
            .unwrap();
        db.add_history("https://rust-lang.org/", "Rust Home", 500)
            .unwrap();

        db.add_history("https://docs.rs/rust", "Docs.rs Rust", 400)
            .unwrap();
        db.add_history("https://docs.rs/rust", "Docs.rs Rust", 450)
            .unwrap();

        db.add_history("https://play.rust-lang.org/", "Rust Playground", 600)
            .unwrap();

        let items = db.autocomplete("rust", 5).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, AutocompleteKind::Bookmark);
        assert_eq!(items[0].url, "https://rust-lang.org/");
        assert_eq!(items[1].kind, AutocompleteKind::History);
        assert_eq!(items[1].url, "https://docs.rs/rust");
        assert_eq!(items[2].kind, AutocompleteKind::History);
        assert_eq!(items[2].url, "https://play.rust-lang.org/");

        let max_items = db.autocomplete("rust", usize::MAX).unwrap();
        assert_eq!(max_items.len(), 3);

        db.add_history("https://example.com/100%_safe", "Safe", 700)
            .unwrap();
        db.add_history("https://example.com/1000xsafe", "Decoy", 800)
            .unwrap();
        let escaped = db.autocomplete("100%_", 5).unwrap();
        assert_eq!(escaped.len(), 1);
        assert_eq!(escaped[0].url, "https://example.com/100%_safe");
    }

    #[test]
    fn file_backed_db_persists_and_fails_cleanly_on_file_parent() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_db_test_{}_{nanos}",
            std::process::id()
        ));
        let db_path = dir.join("browser.db");

        {
            let db = BrowserDb::open(&db_path).unwrap();
            db.add_bookmark("https://labs.google/", "Labs", 123).unwrap();
        }
        {
            let db = BrowserDb::open(&db_path).unwrap();
            assert!(db.is_bookmarked("https://labs.google/").unwrap());
        }

        let blocking_file = dir.join("not_a_dir");
        std::fs::write(&blocking_file, "x").unwrap();
        assert!(BrowserDb::open(&blocking_file.join("browser.db")).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn grouped_bookmarks_upsert_move_list_groups_and_clear_history() {
        let db = BrowserDb::open_in_memory().unwrap();
        assert_eq!(db.list_bookmark_groups().unwrap(), vec!["Genel"]);

        db.add_bookmark_in_group("https://docs.rs/", "Docs", "  Geliştirme  ", 100)
            .unwrap();
        db.add_bookmark_in_group("https://youtube.com/", "YouTube", "Video", 200)
            .unwrap();
        db.add_bookmark_in_group("https://empty-group.example/", "Empty", "   ", 300)
            .unwrap();
        db.add_bookmark_in_group("https://calisma.example/", "Çalışma", "Çalışma", 350)
            .unwrap();

        let groups = db.list_bookmark_groups().unwrap();
        assert_eq!(groups, vec!["Genel", "Çalışma", "Geliştirme", "Video"]);

        // Upsert updates both title and group_name.
        db.add_bookmark_in_group("https://docs.rs/", "Docs.rs", "Araçlar", 400)
            .unwrap();
        let list = db.list_bookmarks().unwrap();
        let docs = list.iter().find(|b| b.url == "https://docs.rs/").unwrap();
        assert_eq!(docs.title, "Docs.rs");
        assert_eq!(docs.group_name, "Araçlar");

        // Move group and reject missing URL.
        assert!(db
            .update_bookmark_group("https://youtube.com/", "   ")
            .unwrap());
        assert!(!db
            .update_bookmark_group("https://missing.example/", "Video")
            .unwrap());
        let list2 = db.list_bookmarks().unwrap();
        assert_eq!(
            list2
                .iter()
                .find(|b| b.url == "https://youtube.com/")
                .unwrap()
                .group_name,
            "Genel"
        );
        assert_eq!(db.list_bookmark_groups().unwrap(), vec!["Genel", "Araçlar", "Çalışma"]);

        // Clear history empties history while leaving bookmarks intact.
        db.add_history("https://docs.rs/", "Docs.rs", 500).unwrap();
        assert_eq!(db.search_history("", 10).unwrap().len(), 1);
        db.clear_history().unwrap();
        assert!(db.search_history("", 10).unwrap().is_empty());
        assert_eq!(db.list_bookmarks().unwrap().len(), 4);
    }

    #[test]
    fn migrates_legacy_bookmarks_table_without_group_name_column() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_db_migrate_test_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("legacy.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL,
                    created_ms INTEGER NOT NULL
                );
                INSERT INTO bookmarks (url, title, created_ms)
                VALUES ('https://labs.google/', 'Google Labs', 42);",
            )
            .unwrap();
        }

        let db = BrowserDb::open(&db_path).unwrap();
        let items = db.list_bookmarks().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://labs.google/");
        assert_eq!(items[0].title, "Google Labs");
        assert_eq!(items[0].group_name, "Genel");
        assert_eq!(db.list_bookmark_groups().unwrap(), vec!["Genel"]);

        // Adding a grouped bookmark after migration succeeds cleanly.
        db.add_bookmark_in_group("https://rust-lang.org/", "Rust", "Kod", 99)
            .unwrap();
        assert_eq!(db.list_bookmark_groups().unwrap(), vec!["Genel", "Kod"]);

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_passwords_import_dedup_strict_host_match_delete_and_clear() {
        let db = BrowserDb::open_in_memory().unwrap();
        assert_eq!(db.count_passwords().unwrap(), 0);

        let batch1 = vec![
            ImportedCredential {
                site_name: "GitHub".to_string(),
                url: "https://www.github.com/login".to_string(),
                host: "github.com".to_string(),
                username: "dev".to_string(),
                password: "pw-1".to_string(),
                note: "first".to_string(),
            },
            ImportedCredential {
                site_name: "Sub".to_string(),
                url: "https://gist.github.com/".to_string(),
                host: "gist.github.com".to_string(),
                username: "dev".to_string(),
                password: "pw-sub".to_string(),
                note: "".to_string(),
            },
        ];
        assert_eq!(db.import_credentials(&batch1, 1000).unwrap(), (2, 0));
        assert_eq!(db.count_passwords().unwrap(), 2);

        // Re-import updates existing (host, username) and inserts new account.
        let batch2 = vec![
            ImportedCredential {
                site_name: "GitHub Pro".to_string(),
                url: "https://github.com/session".to_string(),
                host: "github.com".to_string(),
                username: "dev".to_string(),
                password: "pw-updated".to_string(),
                note: "updated".to_string(),
            },
            ImportedCredential {
                site_name: "Example".to_string(),
                url: "https://example.com/login".to_string(),
                host: "example.com".to_string(),
                username: "ali@example.com".to_string(),
                password: "şifre-123".to_string(),
                note: "".to_string(),
            },
        ];
        assert_eq!(db.import_credentials(&batch2, 2000).unwrap(), (1, 1));
        assert_eq!(db.count_passwords().unwrap(), 3);

        // Strict normalized host match never leaks across unrelated subdomains.
        let gh = db.find_passwords_for_url("https://www.github.com/settings").unwrap();
        assert_eq!(gh.len(), 1);
        assert_eq!(gh[0].site_name, "GitHub Pro");
        assert_eq!(gh[0].note, "updated");
        assert_eq!(
            passwords::decrypt_password(&gh[0].password_blob).unwrap(),
            "pw-updated"
        );
        assert!(db
            .find_passwords_for_url("https://api.github.com/")
            .unwrap()
            .is_empty());
        assert!(db
            .find_passwords_for_url("https://evilgithub.com/")
            .unwrap()
            .is_empty());
        assert!(db.find_passwords_for_url("anvil://home").unwrap().is_empty());

        let all = db.list_passwords(10).unwrap();
        assert_eq!(all.len(), 3);
        assert!(db.list_passwords(0).unwrap().is_empty());
        assert_eq!(db.list_passwords(1).unwrap().len(), 1);

        assert!(db.delete_password(gh[0].id).unwrap());
        assert!(!db.delete_password(gh[0].id).unwrap());
        assert_eq!(db.count_passwords().unwrap(), 2);

        let cleared = db.clear_passwords().unwrap();
        assert_eq!(cleared, 2);
        assert_eq!(db.count_passwords().unwrap(), 0);
    }

    #[test]
    fn saved_passwords_normalize_host_block_downgrade_and_isolate_loopback_ports() {
        let db = BrowserDb::open_in_memory().unwrap();
        let creds = vec![
            // Forged raw host must be ignored in favor of normalized URL host.
            ImportedCredential {
                site_name: "Real".to_string(),
                url: "https://WWW.RealSite.Example/login".to_string(),
                host: "evil.example".to_string(),
                username: "u1".to_string(),
                password: "pw1".to_string(),
                note: String::new(),
            },
            // HTTP-saved credential may upgrade to HTTPS.
            ImportedCredential {
                site_name: "Legacy".to_string(),
                url: "http://legacy.example/login".to_string(),
                host: String::new(),
                username: "u2".to_string(),
                password: "pw2".to_string(),
                note: String::new(),
            },
            // Loopback ports must remain isolated.
            ImportedCredential {
                site_name: "Local3000".to_string(),
                url: "http://localhost:3000/login".to_string(),
                host: "localhost".to_string(),
                username: "dev3000".to_string(),
                password: "pw3000".to_string(),
                note: String::new(),
            },
            ImportedCredential {
                site_name: "LocalIPv6".to_string(),
                url: "http://[::1]:8080/login".to_string(),
                host: "[::1]".to_string(),
                username: "dev6".to_string(),
                password: "pw6".to_string(),
                note: String::new(),
            },
        ];
        assert_eq!(db.import_credentials(&creds, 1000).unwrap(), (4, 0));

        // Forged host does not match; normalized URL host does.
        assert!(db
            .find_passwords_for_url("https://evil.example/")
            .unwrap()
            .is_empty());
        assert_eq!(
            db.find_passwords_for_url("https://realsite.example/account")
                .unwrap()
                .len(),
            1
        );
        // HTTPS -> HTTP downgrade is blocked.
        assert!(db
            .find_passwords_for_url("http://realsite.example/account")
            .unwrap()
            .is_empty());
        // HTTP -> HTTPS upgrade is permitted.
        assert_eq!(
            db.find_passwords_for_url("https://legacy.example/login")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.find_passwords_for_url("http://legacy.example/login")
                .unwrap()
                .len(),
            1
        );
        // Loopback port isolation works for localhost and IPv6 loopback.
        assert_eq!(
            db.find_passwords_for_url("http://localhost:3000/dashboard")
                .unwrap()
                .len(),
            1
        );
        assert!(db
            .find_passwords_for_url("http://localhost:8080/dashboard")
            .unwrap()
            .is_empty());
        assert!(db
            .find_passwords_for_url("http://localhost/dashboard")
            .unwrap()
            .is_empty());
        assert_eq!(
            db.find_passwords_for_url("http://[::1]:8080/settings")
                .unwrap()
                .len(),
            1
        );
        assert!(db
            .find_passwords_for_url("http://[::1]:9000/settings")
            .unwrap()
            .is_empty());
    }
}
