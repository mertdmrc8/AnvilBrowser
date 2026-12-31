use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection};

use crate::passwords::{self, ImportedCredential, SavedPasswordRecord};

pub const DEFAULT_BOOKMARK_GROUP: &str = "Genel";
pub const MIN_SITE_ZOOM: f64 = 0.25;
pub const MAX_SITE_ZOOM: f64 = 5.0;
const LATEST_SCHEMA_VERSION: i32 = 3;

pub type EncryptedExportRow = (String, String, String, Vec<u8>, String);

/// Credential whose password has already been DPAPI-encrypted on a background thread
/// so SQLite writes on the UI thread never block on CryptoAPI/DPAPI calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreEncryptedCredential {
    pub site_name: String,
    pub url: String,
    pub host: String,
    pub username: String,
    pub password_blob: Vec<u8>,
    pub note: String,
}

/// Encrypts imported plaintext credentials with DPAPI (for use on background worker threads)
/// and immediately zeroizes each plaintext password in `creds`.
pub fn encrypt_imported_credentials(
    creds: &mut [ImportedCredential],
) -> Result<Vec<PreEncryptedCredential>, String> {
    let mut out = Vec::with_capacity(creds.len());
    for cred in creds.iter_mut() {
        let host = passwords::normalize_credential_host(&cred.url)
            .or_else(|| passwords::normalize_credential_host(&cred.host));
        let url_trimmed = cred.url.trim().to_string();
        let res = if let Some(host) = host.filter(|_| !url_trimmed.is_empty() && !cred.password.is_empty()) {
            let blob = passwords::encrypt_password(&cred.password);
            // Zeroize plaintext immediately after encryption.
            unsafe {
                passwords::zeroize_bytes(cred.password.as_bytes_mut());
            }
            cred.password.clear();
            let blob = blob?;
            let site_name = if cred.site_name.trim().is_empty() {
                host.clone()
            } else {
                cred.site_name.trim().to_string()
            };
            Some(PreEncryptedCredential {
                site_name,
                url: url_trimmed,
                host,
                username: cred.username.clone(),
                password_blob: blob,
                note: cred.note.clone(),
            })
        } else {
            unsafe {
                passwords::zeroize_bytes(cred.password.as_bytes_mut());
            }
            cred.password.clear();
            None
        };
        if let Some(item) = res {
            out.push(item);
        }
    }
    Ok(out)
}

/// Extracts a normalized lowercase host for per-domain zoom persistence,
/// ignoring internal, blank, `data:`, and `file:` URLs. Preserves loopback ports.
pub fn normalize_site_zoom_host(raw: &str) -> Option<String> {
    passwords::normalize_credential_host(raw)
}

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
    pub bytes_received: i64,
    pub total_bytes: Option<i64>,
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
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;",
        )?;
        Self::init_with_conn(conn)
    }

    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        Self::init_with_conn(conn)
    }

    pub fn checkpoint_and_optimize(&self) {
        let _ = self
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA optimize;");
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
                Ok(tr_search_contains(&haystack, &needle))
            },
        )?;

        let schema_ver: i32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap_or(0);

        if schema_ver < LATEST_SCHEMA_VERSION {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL,
                    visit_count INTEGER NOT NULL DEFAULT 1,
                    last_visited_ms INTEGER NOT NULL,
                    url_folded TEXT NOT NULL DEFAULT '',
                    title_folded TEXT NOT NULL DEFAULT ''
                );
                CREATE INDEX IF NOT EXISTS idx_history_last_visited
                    ON history(last_visited_ms DESC);

                CREATE TABLE IF NOT EXISTS bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL,
                    group_name TEXT NOT NULL DEFAULT 'Genel',
                    sort_order INTEGER NOT NULL DEFAULT 0,
                    created_ms INTEGER NOT NULL,
                    url_folded TEXT NOT NULL DEFAULT '',
                    title_folded TEXT NOT NULL DEFAULT ''
                );
                CREATE INDEX IF NOT EXISTS idx_bookmarks_created
                    ON bookmarks(created_ms DESC);

                CREATE TABLE IF NOT EXISTS downloads (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL,
                    filename TEXT NOT NULL,
                    dest_path TEXT NOT NULL,
                    status TEXT NOT NULL,
                    created_ms INTEGER NOT NULL,
                    bytes_received INTEGER NOT NULL DEFAULT 0,
                    total_bytes INTEGER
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
                    ON saved_passwords(host);

                CREATE TABLE IF NOT EXISTS site_zoom (
                    host TEXT PRIMARY KEY,
                    zoom_factor REAL NOT NULL,
                    updated_ms INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS speed_dial_hidden (
                    domain TEXT PRIMARY KEY,
                    hidden_ms INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS speed_dial_order (
                    domain TEXT PRIMARY KEY,
                    sort_order INTEGER NOT NULL
                );",
            )?;
            ensure_bookmarks_group_column(&conn)?;
            ensure_bookmarks_sort_order_column(&conn)?;
            ensure_downloads_size_columns(&conn)?;
            ensure_folded_search_columns(&conn)?;
            backfill_folded_search_columns(&conn)?;
            conn.execute_batch(
                "DROP INDEX IF EXISTS idx_history_url_folded;
                 DROP INDEX IF EXISTS idx_history_title_folded;
                 DROP INDEX IF EXISTS idx_bookmarks_url_folded;
                 DROP INDEX IF EXISTS idx_bookmarks_title_folded;",
            )?;
            conn.pragma_update(None, "user_version", LATEST_SCHEMA_VERSION)?;
        }
        Ok(Self { conn })
    }

    pub fn add_history(&self, url: &str, title: &str, now_ms: i64) -> Result<(), rusqlite::Error> {
        let normalized_title = if title.trim().is_empty() { "" } else { title };
        let url_folded = fold_tr_index(url);
        let title_folded = fold_tr_index(normalized_title);
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO history (url, title, visit_count, last_visited_ms, url_folded, title_folded)
             VALUES (?1, ?2, 1, ?3, ?4, ?5)
             ON CONFLICT(url) DO UPDATE SET
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE history.title END,
                title_folded = CASE WHEN excluded.title != '' THEN excluded.title_folded ELSE history.title_folded END,
                url_folded = excluded.url_folded,
                visit_count = history.visit_count + 1,
                last_visited_ms = excluded.last_visited_ms",
        )?;
        stmt.execute(params![url, normalized_title, now_ms, url_folded, title_folded])?;
        Ok(())
    }

    pub fn update_history_title(&self, url: &str, title: &str) -> Result<(), rusqlite::Error> {
        let trimmed = title.trim();
        if trimmed.is_empty() || trimmed == url {
            return Ok(());
        }
        let title_folded = fold_tr_index(trimmed);
        let mut stmt = self.conn.prepare_cached(
            "UPDATE history SET title = ?2, title_folded = ?3 WHERE url = ?1",
        )?;
        stmt.execute(params![url, trimmed, title_folded])?;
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
        let needle = fold_tr_index(query.trim());
        if needle.is_empty() {
            let mut stmt = self.conn.prepare_cached(
                "SELECT id, url, title, visit_count, last_visited_ms
                 FROM history
                 ORDER BY last_visited_ms DESC, visit_count DESC, id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![clamp_limit(limit)], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    title: row.get(2)?,
                    visit_count: row.get(3)?,
                    last_visited_ms: row.get(4)?,
                })
            })?;
            return rows.collect();
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, visit_count, last_visited_ms
             FROM history
             WHERE instr(url_folded, ?1) > 0 OR instr(title_folded, ?1) > 0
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
        let _ = self.conn.execute_batch("PRAGMA secure_delete = ON;");
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM history", [])?;
        tx.commit()?;
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    pub fn clear_history_since(&self, cutoff_ms: i64) -> Result<usize, rusqlite::Error> {
        self.conn.execute(
            "DELETE FROM history WHERE last_visited_ms >= ?1",
            params![cutoff_ms],
        )
    }

    pub fn hidden_speed_dial_count(&self) -> Result<usize, rusqlite::Error> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM speed_dial_hidden", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn restore_hidden_speed_dial_domains(&self) -> Result<usize, rusqlite::Error> {
        self.conn.execute("DELETE FROM speed_dial_hidden", [])
    }

    pub fn unhide_speed_dial_domain(&self, url_or_domain: &str) -> Result<bool, rusqlite::Error> {
        let Some(domain) = normalize_speed_dial_key(url_or_domain) else {
            return Ok(false);
        };
        let deleted = self.conn.execute(
            "DELETE FROM speed_dial_hidden WHERE domain = ?1",
            params![domain],
        )?;
        Ok(deleted > 0)
    }

    pub fn hide_speed_dial_domain(
        &self,
        url_or_domain: &str,
        now_ms: i64,
    ) -> Result<bool, String> {
        let Some(domain) = normalize_speed_dial_key(url_or_domain) else {
            return Ok(false);
        };
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| format!("Veritabanı işlemi başlatılamadı: {err}"))?;
        tx.execute(
            "INSERT INTO speed_dial_hidden (domain, hidden_ms)
             VALUES (?1, ?2)
             ON CONFLICT(domain) DO UPDATE SET hidden_ms = excluded.hidden_ms",
            params![domain, now_ms],
        )
        .map_err(|err| format!("Hızlı erişim öğesi gizlenemedi: {err}"))?;
        tx.execute(
            "DELETE FROM speed_dial_order WHERE domain = ?1",
            params![domain],
        )
        .map_err(|err| format!("Hızlı erişim sırası temizlenemedi: {err}"))?;
        tx.commit()
            .map_err(|err| format!("Veritabanı işlemi onaylanamadı: {err}"))?;
        Ok(true)
    }

    pub fn reorder_speed_dial_domains(&self, ordered_urls: &[String]) -> Result<(), String> {
        let mut normalized = Vec::with_capacity(ordered_urls.len());
        let mut seen = HashSet::new();
        for raw in ordered_urls {
            let Some(domain) = normalize_speed_dial_key(raw) else {
                continue;
            };
            if seen.insert(domain.clone()) {
                normalized.push(domain);
            }
        }
        if normalized.is_empty() {
            return Ok(());
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| format!("Veritabanı işlemi başlatılamadı: {err}"))?;
        let hidden: HashSet<String> = {
            let mut stmt = tx
                .prepare("SELECT domain FROM speed_dial_hidden")
                .map_err(|err| format!("Gizli alan adları okunamadı: {err}"))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|err| format!("Gizli alan adları sorgulanamadı: {err}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|err| format!("Gizli alan adları okunamadı: {err}"))?;
            rows.into_iter().collect()
        };
        tx.execute("DELETE FROM speed_dial_order", [])
            .map_err(|err| format!("Hızlı erişim sırası temizlenemedi: {err}"))?;
        let mut sort_idx = 0i64;
        for domain in &normalized {
            if hidden.contains(domain) {
                continue;
            }
            tx.execute(
                "INSERT INTO speed_dial_order (domain, sort_order) VALUES (?1, ?2)",
                params![domain, sort_idx],
            )
            .map_err(|err| format!("Hızlı erişim sırası kaydedilemedi: {err}"))?;
            sort_idx += 1;
        }
        tx.commit()
            .map_err(|err| format!("Veritabanı işlemi onaylanamadı: {err}"))?;
        Ok(())
    }

    pub fn top_visited_sites(&self, limit: usize) -> Result<Vec<HistoryEntry>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let hidden: HashSet<String> = {
            let mut stmt = self
                .conn
                .prepare_cached("SELECT domain FROM speed_dial_hidden")?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().collect()
        };
        let order_map: std::collections::HashMap<String, i64> = {
            let mut stmt = self
                .conn
                .prepare_cached("SELECT domain, sort_order FROM speed_dial_order")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().collect()
        };
        let scan_limit = limit.saturating_mul(50).clamp(200, 2000);
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, visit_count, last_visited_ms
             FROM history
             ORDER BY visit_count DESC, last_visited_ms DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![clamp_limit(scan_limit)], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    title: row.get(2)?,
                    visit_count: row.get(3)?,
                    last_visited_ms: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(select_speed_dial_sites(rows, limit, &hidden, &order_map))
    }

    pub fn delete_history_entry(&self, url: &str) -> Result<bool, rusqlite::Error> {
        let deleted = self
            .conn
            .execute("DELETE FROM history WHERE url = ?1", params![url])?;
        Ok(deleted > 0)
    }

    pub fn delete_history_by_domain(&self, domain: &str) -> Result<usize, rusqlite::Error> {
        let Some(target) = normalize_speed_dial_key(domain) else {
            return Ok(0);
        };
        let tx = self.conn.unchecked_transaction()?;
        let matching_ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id, url FROM history")?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, url) = row?;
                if normalize_speed_dial_key(&url).as_deref() == Some(target.as_str()) {
                    ids.push(id);
                }
            }
            ids
        };
        let mut deleted = 0usize;
        if !matching_ids.is_empty() {
            let mut del_stmt = tx.prepare("DELETE FROM history WHERE id = ?1")?;
            for id in matching_ids {
                deleted += del_stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        Ok(deleted)
    }

    pub fn prune_history(&self, max_rows: usize) -> Result<usize, rusqlite::Error> {
        if max_rows == 0 {
            return self.conn.execute("DELETE FROM history", []);
        }
        self.conn.execute(
            "DELETE FROM history
             WHERE id NOT IN (
                 SELECT id FROM history
                 ORDER BY last_visited_ms DESC, id DESC
                 LIMIT ?1
             )",
            params![clamp_limit(max_rows)],
        )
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
        let url_folded = fold_tr_index(url);
        let title_folded = fold_tr_index(title);
        let next_sort_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM bookmarks WHERE group_name = ?1",
            params![group],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO bookmarks (url, title, group_name, sort_order, created_ms, url_folded, title_folded)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(url) DO UPDATE SET
                title = excluded.title,
                group_name = excluded.group_name,
                sort_order = CASE
                    WHEN bookmarks.group_name = excluded.group_name THEN bookmarks.sort_order
                    ELSE excluded.sort_order
                END,
                created_ms = excluded.created_ms,
                url_folded = excluded.url_folded,
                title_folded = excluded.title_folded",
            params![
                url,
                title,
                group,
                next_sort_order,
                now_ms,
                url_folded,
                title_folded
            ],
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

    pub fn update_bookmark(
        &self,
        old_url: &str,
        new_url: &str,
        title: &str,
        group_name: &str,
    ) -> Result<bool, rusqlite::Error> {
        let group = normalize_bookmark_group(group_name);
        let new_url_trimmed = new_url.trim();
        let title_trimmed = title.trim();
        let url_folded = fold_tr_index(new_url_trimmed);
        let title_folded = fold_tr_index(title_trimmed);
        let updated = self.conn.execute(
            "UPDATE bookmarks SET url = ?1, title = ?2, group_name = ?3, url_folded = ?4, title_folded = ?5 WHERE url = ?6",
            params![new_url_trimmed, title_trimmed, group, url_folded, title_folded, old_url],
        )?;
        Ok(updated > 0)
    }

    pub fn reorder_bookmarks_in_group(
        &self,
        ordered_urls: &[String],
    ) -> Result<(), rusqlite::Error> {
        let tx = self.conn.unchecked_transaction()?;
        for (idx, url) in ordered_urls.iter().enumerate() {
            tx.execute(
                "UPDATE bookmarks SET sort_order = ?1 WHERE url = ?2",
                params![idx as i64, url],
            )?;
        }
        tx.commit()
    }

    pub fn rename_bookmark_group(
        &self,
        old_group: &str,
        new_group: &str,
    ) -> Result<usize, rusqlite::Error> {
        let old_norm = normalize_bookmark_group(old_group);
        let new_norm = normalize_bookmark_group(new_group);
        if old_norm == new_norm {
            return Ok(0);
        }
        self.conn.execute(
            "UPDATE bookmarks SET group_name = ?1 WHERE group_name = ?2",
            params![new_norm, old_norm],
        )
    }

    pub fn delete_bookmark_group(&self, group: &str) -> Result<usize, rusqlite::Error> {
        let norm = normalize_bookmark_group(group);
        if norm == DEFAULT_BOOKMARK_GROUP {
            return Ok(0);
        }
        self.conn.execute(
            "UPDATE bookmarks SET group_name = ?1 WHERE group_name = ?2",
            params![DEFAULT_BOOKMARK_GROUP, norm],
        )
    }

    pub fn import_bookmarks(
        &self,
        items: &[crate::chrome_import::ImportedBookmark],
        now_ms: i64,
    ) -> Result<(usize, usize), rusqlite::Error> {
        let tx = self.conn.unchecked_transaction()?;
        let mut group_max_order: std::collections::HashMap<String, i64> = {
            let mut stmt = tx.prepare(
                "SELECT group_name, COALESCE(MAX(sort_order), -1) FROM bookmarks GROUP BY group_name",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut map = std::collections::HashMap::new();
            for row in rows {
                let (raw_group, max_ord) = row?;
                let norm = normalize_bookmark_group(&raw_group).to_string();
                map.entry(norm)
                    .and_modify(|v: &mut i64| *v = (*v).max(max_ord))
                    .or_insert(max_ord);
            }
            map
        };
        let mut inserted = 0usize;
        let mut updated = 0usize;
        let mut seen_batch = HashSet::new();

        for item in items {
            let trimmed_url = item.url.trim();
            let Some(parsed) = parse_http_url(trimmed_url) else {
                continue;
            };
            let canonical_url = parsed.to_string();
            if !seen_batch.insert(canonical_url.clone()) {
                continue;
            }
            let existed: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM bookmarks WHERE url = ?1)",
                params![canonical_url],
                |row| row.get(0),
            )?;
            let group = normalize_bookmark_group(&item.group_name);
            let title = if item.title.trim().is_empty() {
                canonical_url.as_str()
            } else {
                item.title.trim()
            };
            let url_folded = fold_tr_index(&canonical_url);
            let title_folded = fold_tr_index(title);
            let sort_order = if existed {
                0
            } else {
                let max_ord = group_max_order.entry(group.to_string()).or_insert(-1);
                *max_ord += 1;
                *max_ord
            };
            tx.execute(
                "INSERT INTO bookmarks (url, title, group_name, sort_order, created_ms, url_folded, title_folded)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(url) DO UPDATE SET
                    title = CASE
                        WHEN bookmarks.title IS NOT NULL
                            AND TRIM(bookmarks.title) != ''
                            AND bookmarks.title != bookmarks.url
                        THEN bookmarks.title
                        ELSE excluded.title
                    END,
                    title_folded = CASE
                        WHEN bookmarks.title IS NOT NULL
                            AND TRIM(bookmarks.title) != ''
                            AND bookmarks.title != bookmarks.url
                        THEN bookmarks.title_folded
                        ELSE excluded.title_folded
                    END,
                    url_folded = excluded.url_folded,
                    group_name = CASE
                        WHEN bookmarks.group_name IS NOT NULL
                            AND TRIM(bookmarks.group_name) != ''
                            AND bookmarks.group_name != 'Genel'
                        THEN bookmarks.group_name
                        ELSE excluded.group_name
                    END,
                    sort_order = bookmarks.sort_order,
                    created_ms = bookmarks.created_ms",
                params![
                    canonical_url,
                    title,
                    group,
                    sort_order,
                    now_ms,
                    url_folded,
                    title_folded
                ],
            )?;
            if existed {
                updated += 1;
            } else {
                inserted += 1;
            }
        }

        tx.commit()?;
        Ok((inserted, updated))
    }

    pub fn list_bookmark_groups(&self) -> Result<Vec<String>, rusqlite::Error> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT DISTINCT group_name FROM bookmarks")?;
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
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, group_name, created_ms
             FROM bookmarks
             ORDER BY CASE WHEN group_name = 'Genel' THEN 0 ELSE 1 END,
                      group_name COLLATE NOCASE ASC,
                      group_name ASC,
                      sort_order ASC,
                      created_ms ASC,
                      id ASC",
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
        let mut stmt = self
            .conn
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM bookmarks WHERE url = ?1)")?;
        stmt.query_row(params![url], |row| row.get(0))
    }

    pub fn get_bookmark_by_url(&self, url: &str) -> Result<Option<Bookmark>, rusqlite::Error> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, title, group_name, created_ms
             FROM bookmarks
             WHERE url = ?1",
        )?;
        match stmt.query_row(params![url], |row| {
            let group: String = row.get(3)?;
            Ok(Bookmark {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                group_name: normalize_bookmark_group(&group),
                created_ms: row.get(4)?,
            })
        }) {
            Ok(bm) => Ok(Some(bm)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn get_bookmark_group(&self, url: &str) -> Result<Option<String>, rusqlite::Error> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT group_name FROM bookmarks WHERE url = ?1")?;
        match stmt.query_row(params![url], |row| row.get::<_, String>(0)) {
            Ok(group) => Ok(Some(normalize_bookmark_group(&group))),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err),
        }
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

    pub fn update_download_details(
        &self,
        id: i64,
        filename: &str,
        dest_path: &str,
        status: &str,
    ) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "UPDATE downloads SET filename = ?1, dest_path = ?2, status = ?3 WHERE id = ?4",
            params![filename, dest_path, status, id],
        )?;
        Ok(())
    }

    pub fn update_download_progress(
        &self,
        id: i64,
        bytes_received: i64,
        total_bytes: Option<i64>,
    ) -> Result<(), rusqlite::Error> {
        self.conn.execute(
            "UPDATE downloads
             SET bytes_received = ?1,
                 total_bytes = COALESCE(?2, total_bytes)
             WHERE id = ?3",
            params![bytes_received.max(0), total_bytes.filter(|&t| t > 0), id],
        )?;
        Ok(())
    }

    pub fn delete_download(&self, id: i64) -> Result<bool, rusqlite::Error> {
        let deleted = self
            .conn
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    pub fn clear_downloads(&self) -> Result<usize, rusqlite::Error> {
        self.conn.execute(
            "DELETE FROM downloads WHERE status NOT IN ('in_progress', 'paused')",
            [],
        )
    }

    pub fn mark_stale_downloads_interrupted(&self) -> Result<usize, rusqlite::Error> {
        self.conn.execute(
            "UPDATE downloads SET status = 'interrupted' WHERE status IN ('in_progress', 'downloading', 'paused')",
            [],
        )
    }

    pub fn get_site_zoom(&self, host: &str) -> Option<f64> {
        let norm = normalize_site_zoom_host(host)?;
        let mut stmt = self
            .conn
            .prepare_cached("SELECT zoom_factor FROM site_zoom WHERE host = ?1")
            .ok()?;
        let raw: f64 = stmt.query_row(params![norm], |row| row.get(0)).ok()?;
        raw.is_finite()
            .then(|| raw.clamp(MIN_SITE_ZOOM, MAX_SITE_ZOOM))
    }

    pub fn set_site_zoom(&self, host: &str, zoom: f64) {
        self.set_site_zoom_with_default(host, zoom, 1.0);
    }

    pub fn set_site_zoom_with_default(&self, host: &str, zoom: f64, default_zoom: f64) {
        if !zoom.is_finite() {
            return;
        }
        let Some(norm) = normalize_site_zoom_host(host) else {
            return;
        };
        let clamped = zoom.clamp(MIN_SITE_ZOOM, MAX_SITE_ZOOM);
        let default_clamped = if default_zoom.is_finite() {
            default_zoom.clamp(MIN_SITE_ZOOM, MAX_SITE_ZOOM)
        } else {
            1.0
        };
        if (clamped - default_clamped).abs() < 0.005 {
            self.clear_site_zoom(&norm);
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let _ = self.conn.execute(
            "INSERT INTO site_zoom (host, zoom_factor, updated_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(host) DO UPDATE SET
                zoom_factor = excluded.zoom_factor,
                updated_ms = excluded.updated_ms",
            params![norm, clamped, now_ms],
        );
    }

    pub fn clear_site_zoom(&self, host: &str) {
        let Some(norm) = normalize_site_zoom_host(host) else {
            return;
        };
        let _ = self
            .conn
            .execute("DELETE FROM site_zoom WHERE host = ?1", params![norm]);
    }

    pub fn list_downloads(&self, limit: usize) -> Result<Vec<DownloadEntry>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, url, filename, dest_path, status, created_ms, bytes_received, total_bytes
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
                bytes_received: row.get(6)?,
                total_bytes: row.get(7)?,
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
        let needle = fold_tr_index(query.trim());
        let mut results = Vec::with_capacity(limit.min(64));
        let mut seen = HashSet::new();

        let map_pair = |row: &rusqlite::Row<'_>| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        };

        {
            let mut bm_stmt = if needle.is_empty() {
                self.conn.prepare_cached(
                    "SELECT url, title
                     FROM bookmarks
                     ORDER BY created_ms DESC, id DESC
                     LIMIT ?1",
                )?
            } else {
                self.conn.prepare_cached(
                    "SELECT url, title
                     FROM bookmarks
                     WHERE instr(url_folded, ?1) > 0 OR instr(title_folded, ?1) > 0
                     ORDER BY created_ms DESC, id DESC
                     LIMIT ?2",
                )?
            };
            let bm_rows = if needle.is_empty() {
                bm_stmt.query_map(params![clamp_limit(limit)], map_pair)?
            } else {
                bm_stmt.query_map(params![needle, clamp_limit(limit)], map_pair)?
            };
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
            let mut hist_stmt = if needle.is_empty() {
                self.conn.prepare_cached(
                    "SELECT url, title
                     FROM history
                     ORDER BY visit_count DESC, last_visited_ms DESC, id DESC
                     LIMIT ?1",
                )?
            } else {
                self.conn.prepare_cached(
                    "SELECT url, title
                     FROM history
                     WHERE instr(url_folded, ?1) > 0 OR instr(title_folded, ?1) > 0
                     ORDER BY visit_count DESC, last_visited_ms DESC, id DESC
                     LIMIT ?2",
                )?
            };
            let hist_rows = if needle.is_empty() {
                hist_stmt.query_map(params![clamp_limit(fetch_limit)], map_pair)?
            } else {
                hist_stmt.query_map(params![needle, clamp_limit(fetch_limit)], map_pair)?
            };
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

    /// Inserts credentials that were already DPAPI-encrypted on a background thread so the
    /// UI thread only executes a fast SQLite transaction.
    pub fn import_preencrypted_credentials(
        &self,
        creds: &[PreEncryptedCredential],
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
            if cred.url.trim().is_empty() || cred.password_blob.is_empty() {
                continue;
            }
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
                    url = CASE
                        WHEN LOWER(saved_passwords.url) LIKE 'https://%' AND LOWER(excluded.url) LIKE 'http://%'
                        THEN saved_passwords.url
                        ELSE excluded.url
                    END,
                    password_blob = excluded.password_blob,
                    note = excluded.note,
                    updated_at = excluded.updated_at",
                params![site_name, cred.url.trim(), host, cred.username, cred.password_blob, cred.note, now_ms],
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
                    url = CASE
                        WHEN saved_passwords.url LIKE 'https://%' AND excluded.url LIKE 'http://%'
                        THEN saved_passwords.url
                        ELSE excluded.url
                    END,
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
        let mut stmt = self.conn.prepare_cached(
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
        let mut stmt = self.conn.prepare_cached(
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
        let _ = self.conn.execute_batch("PRAGMA secure_delete = ON;");
        let deleted = self.conn.execute("DELETE FROM saved_passwords", [])?;
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(deleted)
    }

    /// Snapshots encrypted password rows `(site_name, url, username, password_blob, note)`
    /// without performing any DPAPI decryption on the calling thread.
    pub fn list_encrypted_passwords_for_export(&self) -> Result<Vec<EncryptedExportRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT site_name, url, username, password_blob, note
                 FROM saved_passwords
                 ORDER BY site_name ASC, username ASC, id ASC",
            )
            .map_err(|err| format!("Parolalar okunamadı: {err}"))?;
        let raw_rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(|err| format!("Parola satırları okunamadı: {err}"))?;
        raw_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("Parola kaydı okunamadı: {err}"))
    }

    pub fn upsert_single_password(
        &self,
        site_name: &str,
        url: &str,
        username: &str,
        password_plain: &str,
        note: &str,
        now_ms: i64,
    ) -> Result<i64, String> {
        let trimmed_url = url.trim();
        let Some(host) = passwords::normalize_credential_host(trimmed_url) else {
            return Err("Geçersiz site adresi (yalnızca http/https desteklenir).".to_string());
        };
        if password_plain.is_empty() {
            return Err("Parola alanı boş bırakılamaz.".to_string());
        }
        let normalized_url = if trimmed_url.contains("://") {
            trimmed_url.to_string()
        } else {
            format!("https://{trimmed_url}")
        };
        let resolved_name = if site_name.trim().is_empty() {
            host.as_str()
        } else {
            site_name.trim()
        };
        let blob = passwords::encrypt_password(password_plain)?;
        self.conn
            .execute(
                "INSERT INTO saved_passwords (site_name, url, host, username, password_blob, note, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                 ON CONFLICT(host, username) DO UPDATE SET
                    site_name = excluded.site_name,
                    url = CASE
                        WHEN saved_passwords.url LIKE 'https://%' AND excluded.url LIKE 'http://%'
                        THEN saved_passwords.url
                        ELSE excluded.url
                    END,
                    password_blob = excluded.password_blob,
                    note = excluded.note,
                    updated_at = excluded.updated_at",
                params![resolved_name, normalized_url, host, username, blob, note, now_ms],
            )
            .map_err(|err| format!("Parola kaydedilemedi: {err}"))?;
        self.conn
            .query_row(
                "SELECT id FROM saved_passwords WHERE host = ?1 AND username = ?2",
                params![host, username],
                |row| row.get(0),
            )
            .map_err(|err| format!("Kaydedilen parola kimliği okunamadı: {err}"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_password_by_id(
        &self,
        id: i64,
        site_name: &str,
        url: &str,
        username: &str,
        password_plain: Option<&str>,
        note: &str,
        now_ms: i64,
    ) -> Result<bool, String> {
        let trimmed_url = url.trim();
        let Some(host) = passwords::normalize_credential_host(trimmed_url) else {
            return Err("Geçersiz site adresi (yalnızca http/https desteklenir).".to_string());
        };
        let normalized_url = if trimmed_url.contains("://") {
            trimmed_url.to_string()
        } else {
            format!("https://{trimmed_url}")
        };
        let resolved_name = if site_name.trim().is_empty() {
            host.as_str()
        } else {
            site_name.trim()
        };
        let updated = match password_plain {
            Some(plain) => {
                if plain.is_empty() {
                    return Err("Parola alanı boş bırakılamaz.".to_string());
                }
                let blob = passwords::encrypt_password(plain)?;
                self.conn.execute(
                    "UPDATE saved_passwords
                     SET site_name = ?1,
                         url = CASE
                             WHEN saved_passwords.host = ?3
                                 AND LOWER(saved_passwords.url) LIKE 'https://%'
                                 AND LOWER(?2) LIKE 'http://%'
                             THEN saved_passwords.url
                             ELSE ?2
                         END,
                         host = ?3,
                         username = ?4,
                         password_blob = ?5,
                         note = ?6,
                         updated_at = ?7
                     WHERE id = ?8",
                    params![resolved_name, normalized_url, host, username, blob, note, now_ms, id],
                )
            }
            None => self.conn.execute(
                "UPDATE saved_passwords
                 SET site_name = ?1,
                     url = CASE
                         WHEN saved_passwords.host = ?3
                             AND LOWER(saved_passwords.url) LIKE 'https://%'
                             AND LOWER(?2) LIKE 'http://%'
                         THEN saved_passwords.url
                         ELSE ?2
                     END,
                     host = ?3,
                     username = ?4,
                     note = ?5,
                     updated_at = ?6
                 WHERE id = ?7",
                params![resolved_name, normalized_url, host, username, note, now_ms, id],
            ),
        }
        .map_err(|err| {
            if is_unique_constraint_error(&err) {
                "Bu site ve kullanıcı adı için zaten kayıtlı bir şifre bulunuyor.".to_string()
            } else {
                format!("Parola güncellenemedi: {err}")
            }
        })?;
        Ok(updated > 0)
    }

    pub fn get_password_by_id(&self, id: i64) -> Result<Option<SavedPasswordRecord>, rusqlite::Error> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, site_name, url, host, username, password_blob, note, updated_at
             FROM saved_passwords
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], map_saved_password_row)?;
        match rows.next() {
            Some(Ok(rec)) => Ok(Some(rec)),
            Some(Err(err)) => Err(err),
            None => Ok(None),
        }
    }

    pub fn search_passwords(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SavedPasswordRecord>, rusqlite::Error> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let needle = query.trim();
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, site_name, url, host, username, password_blob, note, updated_at
             FROM saved_passwords
             WHERE anvil_contains(site_name, ?1)
                OR anvil_contains(host, ?1)
                OR anvil_contains(username, ?1)
             ORDER BY updated_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![needle, clamp_limit(limit)], map_saved_password_row)?;
        rows.collect()
    }

    pub fn export_passwords_csv(&self) -> Result<String, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT site_name, url, username, password_blob, note
                 FROM saved_passwords
                 ORDER BY site_name ASC, username ASC, id ASC",
            )
            .map_err(|err| format!("Parolalar dışa aktarılamadı: {err}"))?;
        let raw_rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .map_err(|err| format!("Parola satırları okunamadı: {err}"))?;

        let mut plain_rows: Vec<(String, String, String, String, String)> = Vec::new();
        for item in raw_rows {
            let (site_name, url, username, blob, note) =
                item.map_err(|err| format!("Parola kaydı okunamadı: {err}"))?;
            let plain_pw = match passwords::decrypt_password(&blob) {
                Ok(pw) => pw,
                Err(err) => {
                    zeroize_plain_rows(&mut plain_rows);
                    return Err(err);
                }
            };
            plain_rows.push((site_name, url, username, plain_pw, note));
        }

        let csv = passwords::export_credentials_csv(&plain_rows);
        zeroize_plain_rows(&mut plain_rows);
        Ok(csv)
    }
}

impl Drop for BrowserDb {
    fn drop(&mut self) {
        self.checkpoint_and_optimize();
    }
}

fn is_unique_constraint_error(err: &rusqlite::Error) -> bool {
    if let rusqlite::Error::SqliteFailure(code, msg) = err {
        if code.code == rusqlite::ErrorCode::ConstraintViolation {
            return code.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
                || msg
                    .as_deref()
                    .is_some_and(|m| m.contains("UNIQUE constraint failed"));
        }
    }
    err.to_string().contains("UNIQUE constraint failed")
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

fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn is_google_cc_host(host: &str) -> bool {
    host == "google.com"
        || host.ends_with(".google.com")
        || host.starts_with("google.")
        || host.contains(".google.")
}

fn is_yandex_host(host: &str) -> bool {
    host == "yandex.com"
        || host.ends_with(".yandex.com")
        || host.starts_with("yandex.")
        || host.contains(".yandex.")
}

fn has_non_empty_query_param(url: &url::Url, names: &[&str]) -> bool {
    url.query_pairs()
        .any(|(k, v)| names.contains(&k.as_ref()) && !v.trim().is_empty())
}

fn is_noisy_speed_dial_url(parsed: &url::Url) -> bool {
    if !matches!(parsed.scheme(), "http" | "https") {
        return true;
    }
    let Some(raw_host) = parsed.host_str() else {
        return true;
    };
    let host = raw_host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return true;
    }
    let norm_host = host
        .strip_prefix("www.")
        .filter(|rest| rest.contains('.'))
        .unwrap_or(&host);

    const AUTH_HOSTS: &[&str] = &[
        "account.google.com",
        "accounts.google.com",
        "myaccount.google.com",
        "oauth2.googleapis.com",
        "login.microsoftonline.com",
        "login.live.com",
        "appleid.apple.com",
        "auth0.com",
        "okta.com",
        "login.yahoo.com",
        "signin.aws.amazon.com",
        "id.atlassian.com",
    ];
    if AUTH_HOSTS.iter().any(|&d| host_matches_domain(&host, d)) {
        return true;
    }

    let path = parsed.path().to_ascii_lowercase();
    if path == "/search"
        || path.starts_with("/search/")
        || path == "/sp/search"
        || path == "/webhp"
    {
        return true;
    }
    if path == "/results" && has_non_empty_query_param(parsed, &["search_query"]) {
        return true;
    }
    if (is_google_cc_host(norm_host)
        || is_yandex_host(norm_host)
        || host_matches_domain(norm_host, "bing.com")
        || host_matches_domain(norm_host, "duckduckgo.com")
        || norm_host == "search.brave.com"
        || (norm_host == "brave.com" && path.starts_with("/search"))
        || norm_host == "search.yahoo.com"
        || host_matches_domain(norm_host, "ecosia.org")
        || host_matches_domain(norm_host, "kagi.com")
        || host_matches_domain(norm_host, "startpage.com")
        || host_matches_domain(norm_host, "qwant.com"))
        && has_non_empty_query_param(parsed, &["q", "p", "text", "query"])
    {
        return true;
    }

    const AUTH_SEGMENTS: &[&str] = &[
        "login", "signin", "sign-in", "sign_in", "logout", "signout", "sign-out", "oauth",
        "oauth2", "authorize", "sso",
    ];
    path.split('/')
        .any(|seg| !seg.is_empty() && AUTH_SEGMENTS.contains(&seg))
}

fn normalize_speed_dial_domain(parsed: &url::Url) -> Option<String> {
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let stripped = host
        .strip_prefix("www.")
        .filter(|rest| rest.contains('.'))
        .unwrap_or(&host);
    Some(stripped.to_string())
}

fn normalize_speed_dial_key(url_or_domain: &str) -> Option<String> {
    let parsed = parse_http_url(url_or_domain)?;
    normalize_speed_dial_domain(&parsed)
}

fn speed_dial_entry_rank(entry: &HistoryEntry, parsed: &url::Url) -> (u8, u8, std::cmp::Reverse<usize>, i64, i64, i64) {
    let is_root = u8::from(parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none());
    let no_query = u8::from(parsed.query().is_none() && parsed.fragment().is_none());
    (
        is_root,
        no_query,
        std::cmp::Reverse(entry.url.len()),
        entry.visit_count,
        entry.last_visited_ms,
        entry.id,
    )
}

fn is_noisy_speed_dial_title(title: &str) -> bool {
    let folded = fold_tr_unicode(title.trim());
    if folded.is_empty() {
        return false;
    }
    folded.ends_with(" - google'da ara")
        || folded.ends_with(" - google search")
        || folded == "google account"
        || folded == "google hesabı"
        || folded == "google hesabi"
        || folded.ends_with(" - google account")
        || folded.ends_with(" - google hesabı")
        || folded.ends_with(" - google hesabi")
}

fn select_speed_dial_sites(
    rows: Vec<HistoryEntry>,
    limit: usize,
    hidden: &HashSet<String>,
    order_map: &std::collections::HashMap<String, i64>,
) -> Vec<HistoryEntry> {
    struct DomainBucket {
        best: HistoryEntry,
        best_rank: (u8, u8, std::cmp::Reverse<usize>, i64, i64, i64),
        total_visits: i64,
        max_last_visited_ms: i64,
    }

    let mut buckets: std::collections::HashMap<String, DomainBucket> =
        std::collections::HashMap::new();
    for entry in rows {
        let Ok(parsed) = url::Url::parse(entry.url.trim()) else {
            continue;
        };
        if is_noisy_speed_dial_url(&parsed) || is_noisy_speed_dial_title(&entry.title) {
            continue;
        }
        let Some(domain) = normalize_speed_dial_domain(&parsed) else {
            continue;
        };
        if hidden.contains(&domain) {
            continue;
        }
        let rank = speed_dial_entry_rank(&entry, &parsed);
        let visits = entry.visit_count.max(0);
        let ts = entry.last_visited_ms;
        match buckets.get_mut(&domain) {
            Some(bucket) => {
                bucket.total_visits = bucket.total_visits.saturating_add(visits);
                if ts > bucket.max_last_visited_ms {
                    bucket.max_last_visited_ms = ts;
                }
                if rank > bucket.best_rank {
                    bucket.best_rank = rank;
                    bucket.best = entry;
                }
            }
            None => {
                buckets.insert(
                    domain,
                    DomainBucket {
                        best: entry,
                        best_rank: rank,
                        total_visits: visits,
                        max_last_visited_ms: ts,
                    },
                );
            }
        }
    }

    let mut ranked: Vec<(String, DomainBucket)> = buckets.into_iter().collect();
    ranked.sort_by(|(da, a), (db, b)| {
        match (order_map.get(da), order_map.get(db)) {
            (Some(sa), Some(sb)) => sa.cmp(sb),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| b.total_visits.cmp(&a.total_visits))
        .then_with(|| b.max_last_visited_ms.cmp(&a.max_last_visited_ms))
        .then_with(|| b.best.id.cmp(&a.best.id))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, mut b)| {
            b.best.visit_count = b.total_visits;
            b.best.last_visited_ms = b.max_last_visited_ms;
            b.best
        })
        .collect()
}

fn zeroize_plain_rows(rows: &mut Vec<(String, String, String, String, String)>) {
    for (_, _, _, pw, _) in rows.iter_mut() {
        unsafe {
            passwords::zeroize_bytes(pw.as_bytes_mut());
        }
        pw.clear();
    }
    rows.clear();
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
        if passwords::is_loopback_host(sh)
            && passwords::is_loopback_host(ph)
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

fn ensure_bookmarks_sort_order_column(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare("PRAGMA table_info(bookmarks)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !columns.iter().any(|col| col == "sort_order") {
        conn.execute(
            "ALTER TABLE bookmarks ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

fn ensure_downloads_size_columns(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare("PRAGMA table_info(downloads)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    if !columns.iter().any(|col| col == "bytes_received") {
        conn.execute(
            "ALTER TABLE downloads ADD COLUMN bytes_received INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !columns.iter().any(|col| col == "total_bytes") {
        conn.execute("ALTER TABLE downloads ADD COLUMN total_bytes INTEGER", [])?;
    }
    Ok(())
}

fn ensure_folded_search_columns(conn: &Connection) -> Result<(), rusqlite::Error> {
    for table in ["history", "bookmarks"] {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let columns = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        if !columns.iter().any(|col| col == "url_folded") {
            conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN url_folded TEXT NOT NULL DEFAULT ''"),
                [],
            )?;
        }
        if !columns.iter().any(|col| col == "title_folded") {
            conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN title_folded TEXT NOT NULL DEFAULT ''"),
                [],
            )?;
        }
    }
    Ok(())
}

fn backfill_folded_search_columns(conn: &Connection) -> Result<(), rusqlite::Error> {
    let tx = conn.unchecked_transaction()?;
    for table in ["history", "bookmarks"] {
        let rows: Vec<(i64, String, String)> = {
            let mut stmt = tx.prepare(&format!(
                "SELECT id, url, title FROM {table} WHERE url_folded = '' AND url != ''"
            ))?;
            let collected = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        };
        if !rows.is_empty() {
            let mut upd = tx.prepare(&format!(
                "UPDATE {table} SET url_folded = ?1, title_folded = ?2 WHERE id = ?3"
            ))?;
            for (id, url, title) in rows {
                upd.execute(params![fold_tr_index(&url), fold_tr_index(&title), id])?;
            }
        }
    }
    tx.commit()
}

pub(crate) fn fold_tr_index(s: &str) -> String {
    fold_tr_unicode(s).replace('ı', "i")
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

fn fold_tr_turkish(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut prev_was_i = false;
    while let Some(ch) = chars.next() {
        if ch == '\u{0130}' {
            out.push('i');
            prev_was_i = true;
        } else if ch == 'I' {
            if chars.peek() == Some(&'\u{0307}') {
                chars.next();
                out.push('i');
                prev_was_i = true;
            } else {
                out.push('ı');
                prev_was_i = false;
            }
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

pub(crate) fn tr_search_contains(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    fold_tr_unicode(haystack).contains(&fold_tr_unicode(needle))
        || fold_tr_turkish(haystack).contains(&fold_tr_turkish(needle))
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
        assert_eq!(list[0].url, "https://labs.google/");
        assert_eq!(list[1].url, "https://rust-lang.org/");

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

        db.add_history("https://tr.example/isparta", "ISPARTA Gül Festivali", 700)
            .unwrap();
        assert_eq!(db.search_history("ısparta", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("isparta", 10).unwrap().len(), 1);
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

    #[test]
    fn wave2_loopback_ports_do_not_collide_and_https_url_never_downgrades_on_import() {
        let db = BrowserDb::open_in_memory().unwrap();
        let batch1 = vec![
            ImportedCredential {
                site_name: "Dev 3000".to_string(),
                url: "http://localhost:3000/login".to_string(),
                host: String::new(),
                username: "admin".to_string(),
                password: "pw-3000".to_string(),
                note: String::new(),
            },
            ImportedCredential {
                site_name: "Dev 8080".to_string(),
                url: "http://localhost:8080/login".to_string(),
                host: String::new(),
                username: "admin".to_string(),
                password: "pw-8080".to_string(),
                note: String::new(),
            },
            ImportedCredential {
                site_name: "Bank".to_string(),
                url: "https://bank.example/login".to_string(),
                host: String::new(),
                username: "ali".to_string(),
                password: "old-pw".to_string(),
                note: String::new(),
            },
        ];
        assert_eq!(db.import_credentials(&batch1, 1000).unwrap(), (3, 0));
        assert_eq!(db.count_passwords().unwrap(), 3);

        // Same username on localhost:3000 and localhost:8080 keep distinct passwords.
        let p3000 = db.find_passwords_for_url("http://localhost:3000/").unwrap();
        let p8080 = db.find_passwords_for_url("http://localhost:8080/").unwrap();
        assert_eq!(p3000.len(), 1);
        assert_eq!(p8080.len(), 1);
        assert_eq!(passwords::decrypt_password(&p3000[0].password_blob).unwrap(), "pw-3000");
        assert_eq!(passwords::decrypt_password(&p8080[0].password_blob).unwrap(), "pw-8080");

        // Re-import with http:// URL must NOT downgrade existing https:// URL.
        let downgrade = vec![ImportedCredential {
            site_name: "Bank".to_string(),
            url: "http://bank.example/login".to_string(),
            host: String::new(),
            username: "ali".to_string(),
            password: "new-pw".to_string(),
            note: "updated".to_string(),
        }];
        assert_eq!(db.import_credentials(&downgrade, 2000).unwrap(), (0, 1));
        let bank = db.find_passwords_for_url("https://bank.example/").unwrap();
        assert_eq!(bank.len(), 1);
        assert_eq!(bank[0].url, "https://bank.example/login");
        assert_eq!(passwords::decrypt_password(&bank[0].password_blob).unwrap(), "new-pw");
        assert!(db.find_passwords_for_url("http://bank.example/").unwrap().is_empty());
    }

    #[test]
    fn wave2_password_add_edit_search_and_csv_export() {
        let db = BrowserDb::open_in_memory().unwrap();
        let id = db
            .upsert_single_password(
                "İş Bankası",
                "https://www.isbank.com.tr/login",
                "kullanici",
                "gizli123",
                "kişisel",
                1000,
            )
            .unwrap();
        assert_eq!(db.get_password_by_id(id).unwrap().unwrap().host, "isbank.com.tr");

        // Update without replacing password preserves existing encrypted blob.
        assert!(db
            .update_password_by_id(
                id,
                "İş Bankası Kurumsal",
                "https://www.isbank.com.tr/corp",
                "kullanici",
                None,
                "not2",
                2000
            )
            .unwrap());
        let rec = db.get_password_by_id(id).unwrap().unwrap();
        assert_eq!(rec.site_name, "İş Bankası Kurumsal");
        assert_eq!(rec.note, "not2");
        assert_eq!(passwords::decrypt_password(&rec.password_blob).unwrap(), "gizli123");

        // Turkish-aware search across site_name, host, username.
        assert_eq!(db.search_passwords("iş bankası", 10).unwrap().len(), 1);
        assert_eq!(db.search_passwords("ISBANK", 10).unwrap().len(), 1);
        assert_eq!(db.search_passwords("kullanici", 10).unwrap().len(), 1);
        assert!(db.search_passwords("olmayan", 10).unwrap().is_empty());

        // Export CSV round-trips decrypted plaintext cleanly.
        let csv = db.export_passwords_csv().unwrap();
        let parsed = passwords::parse_google_chrome_csv(&csv).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].password, "gizli123");
    }

    #[test]
    fn wave2_bookmarks_edit_reorder_group_ops_import_history_and_downloads() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_bookmark_in_group("https://a.example/", "A", "Eski", 100)
            .unwrap();
        db.add_bookmark_in_group("https://b.example/", "B", "Eski", 200)
            .unwrap();
        db.add_bookmark_in_group("https://c.example/", "C", "Eski", 300)
            .unwrap();

        assert!(db
            .update_bookmark("https://a.example/", "https://a2.example/", "A2", "Yeni")
            .unwrap());
        assert_eq!(db.rename_bookmark_group("Eski", "Yeni").unwrap(), 2);

        db.reorder_bookmarks_in_group(&[
            "https://c.example/".to_string(),
            "https://a2.example/".to_string(),
            "https://b.example/".to_string(),
        ])
        .unwrap();
        let urls: Vec<String> = db.list_bookmarks().unwrap().into_iter().map(|b| b.url).collect();
        assert_eq!(
            urls,
            vec!["https://c.example/", "https://a2.example/", "https://b.example/"]
        );

        assert_eq!(db.delete_bookmark_group("Yeni").unwrap(), 3);
        assert_eq!(db.delete_bookmark_group("Genel").unwrap(), 0);
        assert!(db
            .list_bookmarks()
            .unwrap()
            .iter()
            .all(|b| b.group_name == "Genel"));

        let imported = vec![
            crate::chrome_import::ImportedBookmark {
                url: "https://c.example/".to_string(),
                title: "C Updated".to_string(),
                group_name: "Kod".to_string(),
            },
            crate::chrome_import::ImportedBookmark {
                url: "https://d.example/".to_string(),
                title: "D New".to_string(),
                group_name: "Kod".to_string(),
            },
            crate::chrome_import::ImportedBookmark {
                url: "javascript:alert(1)".to_string(),
                title: "Bad".to_string(),
                group_name: "Kod".to_string(),
            },
        ];
        assert_eq!(db.import_bookmarks(&imported, 500).unwrap(), (1, 1));

        // Re-importing preserves existing custom title, non-default group, and created_ms.
        let custom_url = "https://custom.example/";
        db.add_bookmark_in_group(custom_url, "Benim Başlık", "Özel Grup", 1234)
            .unwrap();
        let reimport = vec![crate::chrome_import::ImportedBookmark {
            url: custom_url.to_string(),
            title: "Chrome Başlığı".to_string(),
            group_name: "Chrome Klasörü".to_string(),
        }];
        assert_eq!(db.import_bookmarks(&reimport, 9999).unwrap(), (0, 1));
        let bm_after = db
            .list_bookmarks()
            .unwrap()
            .into_iter()
            .find(|b| b.url == custom_url)
            .unwrap();
        assert_eq!(bm_after.title, "Benim Başlık");
        assert_eq!(bm_after.group_name, "Özel Grup");
        assert_eq!(bm_after.created_ms, 1234);

        // top_visited_sites orders by visit_count DESC, last_visited_ms DESC.
        db.add_history("https://low.example/", "Low", 900).unwrap();
        db.add_history("https://high.example/", "High", 100).unwrap();
        db.add_history("https://high.example/", "High", 200).unwrap();
        db.add_history("https://mid.example/", "Mid", 300).unwrap();
        db.add_history("https://mid.example/", "Mid", 400).unwrap();
        let top = db.top_visited_sites(2).unwrap();
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].url, "https://mid.example/");
        assert_eq!(top[1].url, "https://high.example/");

        assert!(db.delete_history_entry("https://low.example/").unwrap());
        assert!(!db.delete_history_entry("https://low.example/").unwrap());
        assert_eq!(db.prune_history(1).unwrap(), 1);
        assert_eq!(db.search_history("", 10).unwrap().len(), 1);

        // Downloads details, stale interruption (including paused), delete, clear.
        let d1 = db
            .record_download("https://e/1.zip", "1.zip", "C:\\1.zip", "in_progress", 100)
            .unwrap();
        let d_paused = db
            .record_download("https://e/p.zip", "p.zip", "C:\\p.zip", "paused", 150)
            .unwrap();
        let d2 = db
            .record_download("https://e/2.zip", "2.zip", "C:\\2.zip", "completed", 200)
            .unwrap();
        assert_eq!(db.mark_stale_downloads_interrupted().unwrap(), 2);
        let dlist_after_stale = db.list_downloads(10).unwrap();
        assert_eq!(
            dlist_after_stale
                .iter()
                .find(|d| d.id == d_paused)
                .unwrap()
                .status,
            "interrupted"
        );
        db.update_download_details(d1, "1-final.zip", "C:\\1-final.zip", "completed")
            .unwrap();
        let dlist = db.list_downloads(10).unwrap();
        let r1 = dlist.iter().find(|d| d.id == d1).unwrap();
        assert_eq!(r1.filename, "1-final.zip");
        assert_eq!(r1.status, "completed");
        assert!(db.delete_download(d2).unwrap());
        assert_eq!(db.clear_downloads().unwrap(), 2);
        assert!(db.list_downloads(10).unwrap().is_empty());
    }

    #[test]
    fn site_zoom_crud_clamping_reset_deletion_and_host_normalization() {
        assert_eq!(
            normalize_site_zoom_host("https://WWW.Example.COM/page?a=1"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_site_zoom_host("http://localhost:3000/app"),
            Some("localhost:3000".to_string())
        );
        assert_eq!(normalize_site_zoom_host("anvil://settings"), None);
        assert_eq!(normalize_site_zoom_host("about:blank"), None);
        assert_eq!(normalize_site_zoom_host("data:text/html,hi"), None);
        assert_eq!(normalize_site_zoom_host("file:///C:/index.html"), None);
        assert_eq!(normalize_site_zoom_host("   "), None);

        let db = BrowserDb::open_in_memory().unwrap();
        assert_eq!(db.get_site_zoom("example.com"), None);

        db.set_site_zoom("WWW.Example.COM", 1.25);
        assert_eq!(db.get_site_zoom("https://example.com/other"), Some(1.25));

        // Clamps out-of-range zoom factors cleanly and ignores NaN/Inf.
        db.set_site_zoom("example.com", 9.0);
        assert_eq!(db.get_site_zoom("example.com"), Some(5.0));
        db.set_site_zoom("example.com", 0.05);
        assert_eq!(db.get_site_zoom("example.com"), Some(0.25));
        db.set_site_zoom("example.com", f64::NAN);
        assert_eq!(db.get_site_zoom("example.com"), Some(0.25));

        // Resetting to ~100% deletes the row instead of storing default 1.0.
        db.set_site_zoom("example.com", 1.002);
        assert_eq!(db.get_site_zoom("example.com"), None);
        let row_count: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM site_zoom", [], |r| r.get(0))
            .unwrap();
        assert_eq!(row_count, 0);

        // Custom default_zoom: setting a site to 100% persists 1.0 instead of deleting,
        // while setting it to ~default_zoom deletes the row.
        db.set_site_zoom_with_default("custom.example", 1.0, 1.2);
        assert_eq!(db.get_site_zoom("custom.example"), Some(1.0));
        db.set_site_zoom_with_default("custom.example", 1.202, 1.2);
        assert_eq!(db.get_site_zoom("custom.example"), None);

        // Internal/non-HTTP hosts are never persisted.
        db.set_site_zoom("anvil://home", 1.5);
        db.set_site_zoom("about:blank", 1.5);
        let row_count_after: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM site_zoom", [], |r| r.get(0))
            .unwrap();
        assert_eq!(row_count_after, 0);

        // Loopback ports stay isolated.
        db.set_site_zoom("http://localhost:3000/", 1.4);
        assert_eq!(db.get_site_zoom("http://localhost:3000/a"), Some(1.4));
        assert_eq!(db.get_site_zoom("http://localhost:8080/a"), None);
        db.clear_site_zoom("http://localhost:3000/");
        assert_eq!(db.get_site_zoom("http://localhost:3000/a"), None);
    }

    #[test]
    fn top_visited_sites_deduplicates_domains_and_filters_search_and_auth_urls() {
        let db = BrowserDb::open_in_memory().unwrap();

        // Duplicate YouTube entries across www/bare/video path collapse to one clean root card
        // ranked by combined visit count.
        db.add_history("https://www.youtube.com/", "YouTube", 100)
            .unwrap();
        db.add_history("https://youtube.com/", "YouTube", 120)
            .unwrap();
        for i in 0..5 {
            db.add_history("https://www.youtube.com/watch?v=abc", "Video - YouTube", 200 + i)
                .unwrap();
        }
        // Clean non-root site (no root visit in history).
        for i in 0..4 {
            db.add_history("https://docs.rs/tokio/latest/tokio/", "Tokio Docs", 300 + i)
                .unwrap();
        }
        // Normal root site.
        for i in 0..2 {
            db.add_history("https://github.com/", "GitHub", 400 + i)
                .unwrap();
        }

        // Noisy search result URLs must all be filtered out.
        for (url, title) in [
            ("https://www.google.com/search?q=x", "x - Google'da Ara"),
            ("https://www.google.com.tr/search?q=rust", "rust - Google'da Ara"),
            ("https://duckduckgo.com/?q=anvil", "anvil at DuckDuckGo"),
            ("https://www.bing.com/search?q=browser", "browser - Search"),
            ("https://yandex.com.tr/search/?text=haber", "haber — Yandex"),
            ("https://search.brave.com/search?q=test", "test - Brave Search"),
            ("https://www.youtube.com/results?search_query=music", "music - YouTube"),
            ("https://www.google.com/webhp?q=test", "Google"),
        ] {
            for i in 0..10 {
                db.add_history(url, title, 500 + i).unwrap();
            }
        }

        // Auth / OAuth / sign-in URLs and noisy Google search/account titles must all be filtered out.
        for (url, title) in [
            ("https://account.google.com/", "Google Account"),
            ("https://accounts.google.com/ServiceLogin", "Oturum açın"),
            ("https://myaccount.google.com/", "Google Hesabı"),
            ("https://example.net/results", "flow - Google'da Ara"),
            ("https://example.net/alt", "flow - Google Search"),
            ("https://example.net/acct", "Google Hesabı"),
            ("https://login.microsoftonline.com/common/oauth2/authorize", "Sign in"),
            ("https://login.live.com/", "Microsoft account"),
            ("https://appleid.apple.com/sign-in", "Apple ID"),
            ("https://tenant.auth0.com/u/login", "Log in"),
            ("https://company.okta.com/", "Okta"),
            ("https://example.com/login", "Login"),
            ("https://example.org/signin?next=/", "Sign in"),
            ("https://github.com/login/oauth/authorize?client_id=1", "Authorize"),
            ("anvil://home", "Yeni Sekme"),
            ("about:blank", "Blank"),
        ] {
            for i in 0..10 {
                db.add_history(url, title, 600 + i).unwrap();
            }
        }

        let top = db.top_visited_sites(8).unwrap();
        assert_eq!(top.len(), 3, "got: {top:?}");
        assert_eq!(top[0].url, "https://youtube.com/");
        assert_eq!(top[0].visit_count, 7);
        assert_eq!(top[1].url, "https://docs.rs/tokio/latest/tokio/");
        assert_eq!(top[1].visit_count, 4);
        assert_eq!(top[2].url, "https://github.com/");
        assert_eq!(top[2].visit_count, 2);
    }

    #[test]
    fn speed_dial_hide_preserves_history_and_reorder_persists_custom_order() {
        let db = BrowserDb::open_in_memory().unwrap();
        for i in 0..5 {
            db.add_history("https://alpha.example/", "Alpha", 100 + i)
                .unwrap();
        }
        for i in 0..3 {
            db.add_history("https://beta.example/", "Beta", 200 + i)
                .unwrap();
        }
        db.add_history("https://gamma.example/", "Gamma", 300)
            .unwrap();
        db.add_history("https://delta.example/", "Delta", 400)
            .unwrap();

        // Default order is by combined visit_count DESC, last_visited_ms DESC.
        let initial: Vec<String> = db
            .top_visited_sites(8)
            .unwrap()
            .into_iter()
            .map(|e| e.url)
            .collect();
        assert_eq!(
            initial,
            vec![
                "https://alpha.example/",
                "https://beta.example/",
                "https://delta.example/",
                "https://gamma.example/",
            ]
        );

        // Reordering puts specified domains first in exact sort_order; remaining follow by visits.
        db.reorder_speed_dial_domains(&[
            "https://www.gamma.example/path".to_string(),
            "https://beta.example/".to_string(),
            "https://gamma.example/".to_string(),
        ])
        .unwrap();
        let reordered: Vec<String> = db
            .top_visited_sites(8)
            .unwrap()
            .into_iter()
            .map(|e| e.url)
            .collect();
        assert_eq!(
            reordered,
            vec![
                "https://gamma.example/",
                "https://beta.example/",
                "https://alpha.example/",
                "https://delta.example/",
            ]
        );

        // Hiding removes normalized domain from Speed Dial & custom order without deleting history.
        assert!(db
            .hide_speed_dial_domain("https://www.gamma.example/foo", 999)
            .unwrap());
        assert!(!db.hide_speed_dial_domain("javascript:alert(1)", 999).unwrap());
        let after_hide: Vec<String> = db
            .top_visited_sites(8)
            .unwrap()
            .into_iter()
            .map(|e| e.url)
            .collect();
        assert_eq!(
            after_hide,
            vec![
                "https://beta.example/",
                "https://alpha.example/",
                "https://delta.example/",
            ]
        );
        // History entry is untouched.
        assert_eq!(db.search_history("gamma.example", 10).unwrap().len(), 1);

        // Stale reorder including a hidden domain must NOT re-insert it into speed_dial_order.
        db.reorder_speed_dial_domains(&[
            "https://gamma.example/".to_string(),
            "https://delta.example/".to_string(),
        ])
        .unwrap();
        let hidden_order_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM speed_dial_order WHERE domain = 'gamma.example'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hidden_order_count, 0);

        // clear_history preserves curated speed_dial_hidden and speed_dial_order preferences.
        db.clear_history().unwrap();
        assert_eq!(db.hidden_speed_dial_count().unwrap(), 1);
        let remaining_order: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM speed_dial_order", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining_order, 1);

        // unhide_speed_dial_domain & restore_hidden_speed_dial_domains work cleanly.
        assert!(db
            .unhide_speed_dial_domain("https://www.gamma.example/path")
            .unwrap());
        assert_eq!(db.hidden_speed_dial_count().unwrap(), 0);
        assert!(db
            .hide_speed_dial_domain("https://alpha.example/", 1000)
            .unwrap());
        assert!(db
            .hide_speed_dial_domain("https://beta.example/", 1001)
            .unwrap());
        assert_eq!(db.hidden_speed_dial_count().unwrap(), 2);
        assert_eq!(db.restore_hidden_speed_dial_domains().unwrap(), 2);
        assert_eq!(db.hidden_speed_dial_count().unwrap(), 0);

        // clear_history_since deletes only entries at or after cutoff_ms.
        db.add_history("https://old.example/", "Old", 1_000).unwrap();
        db.add_history("https://recent.example/", "Recent", 5_000)
            .unwrap();
        assert_eq!(db.clear_history_since(3_000).unwrap(), 1);
        let left = db.search_history("", 10).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].url, "https://old.example/");
    }

    #[test]
    fn wave1_downloads_size_columns_persist_and_migrate_legacy_schema() {
        // Fresh DB persists bytes_received and total_bytes via update_download_progress.
        let db = BrowserDb::open_in_memory().unwrap();
        let id = db
            .record_download("https://e/app.zip", "app.zip", "C:\\app.zip", "in_progress", 1000)
            .unwrap();
        db.update_download_progress(id, 4096, Some(8192)).unwrap();
        db.update_download_details(id, "app.zip", "C:\\app.zip", "completed")
            .unwrap();
        let rows = db.list_downloads(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].bytes_received, 4096);
        assert_eq!(rows[0].total_bytes, Some(8192));

        // Passing None for total_bytes preserves previously recorded total_bytes.
        db.update_download_progress(id, 8192, None).unwrap();
        let rows2 = db.list_downloads(10).unwrap();
        assert_eq!(rows2[0].bytes_received, 8192);
        assert_eq!(rows2[0].total_bytes, Some(8192));

        // Legacy table without bytes_received / total_bytes migrates idempotently.
        let legacy_conn = Connection::open_in_memory().unwrap();
        legacy_conn
            .execute_batch(
                "CREATE TABLE downloads (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    url TEXT NOT NULL,
                    filename TEXT NOT NULL,
                    dest_path TEXT NOT NULL,
                    status TEXT NOT NULL,
                    created_ms INTEGER NOT NULL
                );
                INSERT INTO downloads (url, filename, dest_path, status, created_ms)
                VALUES ('https://legacy/f.bin', 'f.bin', 'C:\\f.bin', 'completed', 500);",
            )
            .unwrap();
        let migrated = BrowserDb::init_with_conn(legacy_conn).unwrap();
        let mrows = migrated.list_downloads(10).unwrap();
        assert_eq!(mrows.len(), 1);
        assert_eq!(mrows[0].filename, "f.bin");
        assert_eq!(mrows[0].bytes_received, 0);
        assert_eq!(mrows[0].total_bytes, None);
    }

    #[test]
    fn wave2_sqlite_hardening_preencrypted_import_update_guard_and_canonical_bookmarks() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_wave2_db_test_{}_{nanos}",
            std::process::id()
        ));
        let db_path = dir.join("browser.db");

        {
            let db = BrowserDb::open(&db_path).unwrap();
            let secure_del: i32 = db
                .conn
                .query_row("PRAGMA secure_delete", [], |r| r.get(0))
                .unwrap();
            assert_eq!(secure_del, 1);
            let user_ver: i32 = db
                .conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(user_ver, LATEST_SCHEMA_VERSION);

            // Canonical bookmark import dedups https://example.com and https://example.com/.
            let items = vec![
                crate::chrome_import::ImportedBookmark {
                    url: "https://example.com".to_string(),
                    title: "Example".to_string(),
                    group_name: "Work / Docs".to_string(),
                },
                crate::chrome_import::ImportedBookmark {
                    url: "https://example.com/".to_string(),
                    title: "Example Duplicate".to_string(),
                    group_name: "Work / Docs".to_string(),
                },
            ];
            let (ins, upd) = db.import_bookmarks(&items, 1000).unwrap();
            assert_eq!((ins, upd), (1, 0));
            assert_eq!(db.list_bookmarks().unwrap().len(), 1);

            // Pre-encrypted credentials import & update_password_by_id hardening.
            let mut raw_creds = vec![
                ImportedCredential {
                    site_name: "Bank".to_string(),
                    url: "https://bank.example/login".to_string(),
                    host: "bank.example".to_string(),
                    username: "alice".to_string(),
                    password: "secret1".to_string(),
                    note: String::new(),
                },
                ImportedCredential {
                    site_name: "Bank".to_string(),
                    url: "https://bank.example/login".to_string(),
                    host: "bank.example".to_string(),
                    username: "bob".to_string(),
                    password: "secret2".to_string(),
                    note: String::new(),
                },
            ];
            let pre = encrypt_imported_credentials(&mut raw_creds).unwrap();
            assert!(raw_creds[0].password.is_empty());
            assert_eq!(db.import_preencrypted_credentials(&pre, 2000).unwrap(), (2, 0));

            let all_pw = db.list_passwords(10).unwrap();
            let alice = all_pw.iter().find(|p| p.username == "alice").unwrap();
            // Attempting https -> http downgrade on same host preserves https://.
            assert!(db
                .update_password_by_id(
                    alice.id,
                    "Bank",
                    "http://bank.example/login",
                    "alice",
                    None,
                    "note",
                    3000,
                )
                .unwrap());
            let alice_after = db.get_password_by_id(alice.id).unwrap().unwrap();
            assert!(alice_after.url.starts_with("https://"));

            // Duplicate (host, username) returns clean Turkish error instead of raw SQLite UNIQUE error.
            let dup_err = db
                .update_password_by_id(
                    alice.id,
                    "Bank",
                    "https://bank.example/login",
                    "bob",
                    None,
                    "",
                    4000,
                )
                .unwrap_err();
            assert!(dup_err.contains("zaten kayıtlı"), "got: {dup_err}");
            assert!(!dup_err.contains("UNIQUE constraint"), "got: {dup_err}");

            db.checkpoint_and_optimize();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmarks_append_sort_order_and_keep_groups_non_interleaved() {
        let db = BrowserDb::open_in_memory().unwrap();
        // Add bookmarks across Genel, Alpha, and Beta.
        db.add_bookmark_in_group("https://beta1.example/", "Beta 1", "Beta", 100)
            .unwrap();
        db.add_bookmark_in_group("https://genel1.example/", "Genel 1", "Genel", 200)
            .unwrap();
        db.add_bookmark_in_group("https://alpha1.example/", "Alpha 1", "Alpha", 300)
            .unwrap();
        db.add_bookmark_in_group("https://alpha2.example/", "Alpha 2", "Alpha", 400)
            .unwrap();
        db.add_bookmark_in_group("https://beta2.example/", "Beta 2", "Beta", 500)
            .unwrap();

        // Reorder Alpha; Beta and Genel must not interleave with Alpha.
        db.reorder_bookmarks_in_group(&[
            "https://alpha2.example/".to_string(),
            "https://alpha1.example/".to_string(),
        ])
        .unwrap();

        // Adding a new bookmark to Alpha appends at the end (after alpha1), not index 0.
        db.add_bookmark_in_group("https://alpha3.example/", "Alpha 3", "Alpha", 600)
            .unwrap();
        db.add_bookmark_in_group("https://genel2.example/", "Genel 2", "Genel", 700)
            .unwrap();

        let urls: Vec<String> = db.list_bookmarks().unwrap().into_iter().map(|b| b.url).collect();
        assert_eq!(
            urls,
            vec![
                "https://genel1.example/",
                "https://genel2.example/",
                "https://alpha2.example/",
                "https://alpha1.example/",
                "https://alpha3.example/",
                "https://beta1.example/",
                "https://beta2.example/",
            ]
        );
    }

    #[test]
    fn list_bookmarks_case_sensitive_tie_breaker_and_get_bookmark_by_url() {
        let db = BrowserDb::open_in_memory().unwrap();
        // Interleave case-differing group names ("Alpha" vs "alpha") to verify deterministic
        // contiguous grouping via `group_name COLLATE NOCASE ASC, group_name ASC`.
        db.add_bookmark_in_group("https://lower1.example/", "Lower 1", "alpha", 100)
            .unwrap();
        db.add_bookmark_in_group("https://upper1.example/", "Upper 1", "Alpha", 200)
            .unwrap();
        db.add_bookmark_in_group("https://lower2.example/", "Lower 2", "alpha", 300)
            .unwrap();
        db.add_bookmark_in_group("https://upper2.example/", "Upper 2", "Alpha", 400)
            .unwrap();

        let groups_in_order: Vec<String> = db
            .list_bookmarks()
            .unwrap()
            .into_iter()
            .map(|b| b.group_name)
            .collect();
        assert_eq!(
            groups_in_order,
            vec!["Alpha", "Alpha", "alpha", "alpha"],
            "case-differing groups must be deterministically ordered and never interleaved"
        );

        // get_bookmark_by_url returns saved custom title & normalized group, or None when absent.
        assert_eq!(db.get_bookmark_by_url("https://missing.example/").unwrap(), None);
        db.update_bookmark(
            "https://upper1.example/",
            "https://upper1.example/",
            "Custom Saved Title",
            "Alpha",
        )
        .unwrap();
        let fetched = db
            .get_bookmark_by_url("https://upper1.example/")
            .unwrap()
            .expect("bookmark must be found");
        assert_eq!(fetched.title, "Custom Saved Title");
        assert_eq!(fetched.group_name, "Alpha");
    }

    #[test]
    fn import_bookmarks_appends_after_existing_user_ordered_rows() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_bookmark_in_group("https://a.example/", "A", "Work", 100)
            .unwrap();
        db.add_bookmark_in_group("https://b.example/", "B", "Work", 200)
            .unwrap();
        db.add_bookmark_in_group("https://c.example/", "C", "Work", 300)
            .unwrap();
        db.reorder_bookmarks_in_group(&[
            "https://c.example/".to_string(),
            "https://a.example/".to_string(),
            "https://b.example/".to_string(),
        ])
        .unwrap();
        db.add_bookmark_in_group("https://g1.example/", "G1", "Genel", 400)
            .unwrap();
        db.add_bookmark_in_group("https://g2.example/", "G2", "Genel", 500)
            .unwrap();

        let imported = vec![
            crate::chrome_import::ImportedBookmark {
                url: "https://b.example/".to_string(),
                title: "B Reimport".to_string(),
                group_name: "Work".to_string(),
            },
            crate::chrome_import::ImportedBookmark {
                url: "https://d.example/".to_string(),
                title: "D".to_string(),
                group_name: "Work".to_string(),
            },
            crate::chrome_import::ImportedBookmark {
                url: "https://e.example/".to_string(),
                title: "E".to_string(),
                group_name: "Work".to_string(),
            },
            crate::chrome_import::ImportedBookmark {
                url: "https://g3.example/".to_string(),
                title: "G3".to_string(),
                group_name: "Genel".to_string(),
            },
        ];
        let (ins, upd) = db.import_bookmarks(&imported, 50).unwrap();
        assert_eq!((ins, upd), (3, 1));

        let urls: Vec<String> = db.list_bookmarks().unwrap().into_iter().map(|b| b.url).collect();
        assert_eq!(
            urls,
            vec![
                "https://g1.example/",
                "https://g2.example/",
                "https://g3.example/",
                "https://c.example/",
                "https://a.example/",
                "https://b.example/",
                "https://d.example/",
                "https://e.example/",
            ]
        );
    }

    #[test]
    fn delete_history_by_domain_matches_case_insensitively_and_preserves_other_domains() {
        let db = BrowserDb::open_in_memory().unwrap();
        db.add_history("https://example.com/a", "A", 100).unwrap();
        db.add_history("http://WWW.Example.COM/b?x=1", "B", 200)
            .unwrap();
        db.add_history("https://example.com:8443/c", "C", 300)
            .unwrap();
        db.add_history("https://sub.example.com/d", "Sub", 400)
            .unwrap();
        db.add_history("https://other.org/?ref=example.com", "Other", 500)
            .unwrap();

        assert_eq!(db.delete_history_by_domain("   ").unwrap(), 0);
        assert_eq!(db.delete_history_by_domain("WWW.EXAMPLE.COM").unwrap(), 3);

        let remaining: Vec<String> = db
            .search_history("", 20)
            .unwrap()
            .into_iter()
            .map(|h| h.url)
            .collect();
        assert_eq!(
            remaining,
            vec![
                "https://other.org/?ref=example.com",
                "https://sub.example.com/d",
            ]
        );
        assert_eq!(db.delete_history_by_domain("example.com").unwrap(), 0);
        assert_eq!(db.delete_history_by_domain("sub.example.com").unwrap(), 1);
        assert_eq!(db.search_history("", 20).unwrap().len(), 1);
    }

    #[test]
    fn update_history_title_updates_title_and_folded_index_without_inflating_visit_count() {
        let db = BrowserDb::open_in_memory().unwrap();
        let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        db.add_history(url, "", 1_000).unwrap();

        // Real title arriving later updates title & title_folded without bumping visit_count.
        db.update_history_title(url, "  İstanbul Akşamları — Canlı Yayın  ")
            .unwrap();
        let rows = db.search_history("istanbul", 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].url, url);
        assert_eq!(rows[0].title, "İstanbul Akşamları — Canlı Yayın");
        assert_eq!(rows[0].visit_count, 1);

        // Blank or URL-identical titles are ignored and never clobber the real title.
        db.update_history_title(url, "   ").unwrap();
        db.update_history_title(url, url).unwrap();
        let after = db.search_history("", 10).unwrap();
        assert_eq!(after[0].title, "İstanbul Akşamları — Canlı Yayın");
        assert_eq!(after[0].visit_count, 1);
    }
}
