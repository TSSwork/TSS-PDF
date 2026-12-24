use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tss_core::{CheckStatus, DocumentFormat};
use walkdir::WalkDir;

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("source not found: {0}")]
    SourceNotFound(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: i64,
    pub root_path: PathBuf,
    pub is_pin: bool,
    pub covered_by: Option<PathBuf>,
    pub partially_indexed: bool,
    pub last_refreshed: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub id: i64,
    pub path: PathBuf,
    pub name: String,
    pub format: DocumentFormat,
    pub size_bytes: u64,
    pub modified_epoch_secs: i64,
    pub check_status: CheckStatus,
    pub last_checked_sha256: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    pub enabled_formats: HashSet<DocumentFormat>,
    pub excluded_paths: Vec<PathBuf>,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        let mut enabled_formats = HashSet::new();
        enabled_formats.insert(DocumentFormat::Pdf);
        Self {
            enabled_formats,
            excluded_paths: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DiscoveryReport {
    pub discovered: usize,
    pub skipped_unreadable: usize,
    pub skipped_symlinks: usize,
    pub removed_missing: usize,
    pub completed: bool,
}

pub struct Catalog {
    conn: Connection,
}

impl Catalog {
    pub fn open(db_path: &Path) -> Result<Self, CatalogError> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS schema_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sources (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                root_path TEXT NOT NULL UNIQUE,
                is_pin INTEGER NOT NULL DEFAULT 0,
                covered_by TEXT,
                partially_indexed INTEGER NOT NULL DEFAULT 0,
                last_refreshed TEXT
            );
            CREATE TABLE IF NOT EXISTS documents (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                name TEXT NOT NULL,
                format TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                modified_epoch_secs INTEGER NOT NULL,
                check_status_json TEXT NOT NULL,
                last_checked_sha256 TEXT
            );
            CREATE TABLE IF NOT EXISTS document_tags (
                document_id INTEGER NOT NULL,
                tag_name TEXT NOT NULL,
                PRIMARY KEY (document_id, tag_name),
                FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
            );
            INSERT OR IGNORE INTO schema_meta (key, value) VALUES ('schema_version', '1');
            ",
        )?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<u32, CatalogError> {
        let v: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM schema_meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(v.and_then(|s| s.parse().ok()).unwrap_or(1))
    }

    pub fn add_location(
        &mut self,
        root: &Path,
        options: &DiscoveryOptions,
    ) -> Result<(SourceRecord, DiscoveryReport), CatalogError> {
        let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let canonical_str = canonical.to_string_lossy().to_string();

        // Check if this exact location already exists.
        if let Some(existing) = self.get_source_by_path(&canonical)? {
            let report = if existing.is_pin {
                DiscoveryReport {
                    completed: true,
                    ..Default::default()
                }
            } else {
                self.refresh_location(&canonical, options)?
            };
            let refreshed = self.get_source_by_path(&canonical)?.unwrap_or(existing);
            return Ok((refreshed, report));
        }

        // Check if an existing non-pin source already covers this folder -> pin without re-traversing.
        let existing_sources = self.list_sources()?;
        let covering_parent = existing_sources
            .iter()
            .find(|s| !s.is_pin && canonical.starts_with(&s.root_path) && canonical != s.root_path)
            .map(|s| s.root_path.clone());

        let is_pin = covering_parent.is_some();
        let covered_by_str = covering_parent
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());

        self.conn.execute(
            "INSERT INTO sources (root_path, is_pin, covered_by, partially_indexed, last_refreshed)
             VALUES (?1, ?2, ?3, 0, NULL)",
            params![canonical_str, is_pin as i64, covered_by_str],
        )?;

        // If the newly added root covers an existing narrower source, convert the narrower one to a pin.
        if !is_pin {
            for s in &existing_sources {
                if !s.is_pin && s.root_path.starts_with(&canonical) && s.root_path != canonical {
                    self.conn.execute(
                        "UPDATE sources SET is_pin = 1, covered_by = ?1 WHERE id = ?2",
                        params![canonical_str, s.id],
                    )?;
                }
            }
        }

        let report = if is_pin {
            DiscoveryReport {
                completed: true,
                ..Default::default()
            }
        } else {
            self.refresh_location(&canonical, options)?
        };

        let source = self
            .get_source_by_path(&canonical)?
            .ok_or_else(|| CatalogError::SourceNotFound(canonical_str))?;
        Ok((source, report))
    }

    pub fn refresh_location(
        &mut self,
        root: &Path,
        options: &DiscoveryOptions,
    ) -> Result<DiscoveryReport, CatalogError> {
        let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let canonical_str = canonical.to_string_lossy().to_string();

        if !canonical.exists() {
            // Preserve entries for offline/inaccessible locations.
            return Ok(DiscoveryReport {
                completed: false,
                ..Default::default()
            });
        }

        let mut report = DiscoveryReport::default();
        let mut seen_paths = HashSet::new();
        let not_checked_json = serde_json::to_string(&CheckStatus::NotChecked)?;

        for entry_res in WalkDir::new(&canonical).follow_links(false) {
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    report.skipped_unreadable += 1;
                    continue;
                }
            };

            let path = entry.path();
            if entry.file_type().is_symlink() {
                report.skipped_symlinks += 1;
                continue;
            }
            if options.excluded_paths.iter().any(|ex| path.starts_with(ex)) {
                continue;
            }
            if !entry.file_type().is_file() {
                continue;
            }

            let Some(format) = DocumentFormat::from_extension(path) else {
                continue;
            };
            if !options.enabled_formats.contains(&format) {
                continue;
            }

            let Ok(meta) = entry.metadata() else {
                report.skipped_unreadable += 1;
                continue;
            };
            let size_bytes = meta.len();
            let modified_epoch_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            let path_str = path.to_string_lossy().to_string();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let format_str = serde_json::to_string(&format)?;

            self.conn.execute(
                "INSERT INTO documents (path, name, format, size_bytes, modified_epoch_secs, check_status_json, last_checked_sha256)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
                 ON CONFLICT(path) DO UPDATE SET
                   name = excluded.name,
                   format = excluded.format,
                   size_bytes = excluded.size_bytes,
                   modified_epoch_secs = excluded.modified_epoch_secs",
                params![
                    path_str,
                    name,
                    format_str,
                    size_bytes as i64,
                    modified_epoch_secs,
                    not_checked_json
                ],
            )?;

            seen_paths.insert(path_str);
            report.discovered += 1;
        }

        // Remove missing entries strictly under this accessible location.
        let prefix = if canonical_str.ends_with(std::path::MAIN_SEPARATOR) {
            canonical_str.clone()
        } else {
            format!("{canonical_str}{}", std::path::MAIN_SEPARATOR)
        };
        let mut stmt = self
            .conn
            .prepare("SELECT id, path FROM documents WHERE path LIKE ?1")?;
        let existing: Vec<(i64, String)> = stmt
            .query_map(params![format!("{prefix}%")], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .filter_map(Result::ok)
            .collect();
        drop(stmt);

        for (id, p) in existing {
            if !seen_paths.contains(&p) && !Path::new(&p).exists() {
                self.conn
                    .execute("DELETE FROM documents WHERE id = ?1", params![id])?;
                report.removed_missing += 1;
            }
        }

        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE sources SET partially_indexed = 0, last_refreshed = ?1 WHERE root_path = ?2",
            params![now, canonical_str],
        )?;
        report.completed = true;
        Ok(report)
    }

    pub fn remove_location(&mut self, root: &Path) -> Result<usize, CatalogError> {
        let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let canonical_str = canonical.to_string_lossy().to_string();
        let affected = self.conn.execute(
            "DELETE FROM sources WHERE root_path = ?1",
            params![canonical_str],
        )?;
        if affected == 0 {
            return Err(CatalogError::SourceNotFound(canonical_str));
        }

        // Delete documents not covered by any remaining non-pin source.
        let remaining_sources: Vec<PathBuf> = self
            .list_sources()?
            .into_iter()
            .filter(|s| !s.is_pin)
            .map(|s| s.root_path)
            .collect();

        let docs = self.list_documents()?;
        let mut removed = 0usize;
        for doc in docs {
            let still_covered = remaining_sources
                .iter()
                .any(|src| doc.path.starts_with(src));
            if !still_covered {
                self.conn
                    .execute("DELETE FROM documents WHERE id = ?1", params![doc.id])?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub fn assign_tag(&mut self, path: &Path, tag: &str) -> Result<(), CatalogError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(doc) = self.get_document_by_path(&canonical)? {
            self.conn.execute(
                "INSERT OR IGNORE INTO document_tags (document_id, tag_name) VALUES (?1, ?2)",
                params![doc.id, tag],
            )?;
        }
        Ok(())
    }

    pub fn remove_tag(&mut self, path: &Path, tag: &str) -> Result<(), CatalogError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(doc) = self.get_document_by_path(&canonical)? {
            self.conn.execute(
                "DELETE FROM document_tags WHERE document_id = ?1 AND tag_name = ?2",
                params![doc.id, tag],
            )?;
        }
        Ok(())
    }

    pub fn list_documents(&self) -> Result<Vec<DocumentRecord>, CatalogError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, path, name, format, size_bytes, modified_epoch_secs, check_status_json, last_checked_sha256
             FROM documents ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
            ))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let (id, path, name, format_json, size_bytes, modified, status_json, sha) = row?;
            let format: DocumentFormat = serde_json::from_str(&format_json)?;
            let check_status: CheckStatus = serde_json::from_str(&status_json)?;
            let tags = self.tags_for_document(id)?;
            out.push(DocumentRecord {
                id,
                path: PathBuf::from(path),
                name,
                format,
                size_bytes: size_bytes as u64,
                modified_epoch_secs: modified,
                check_status,
                last_checked_sha256: sha,
                tags,
            });
        }
        Ok(out)
    }

    pub fn list_sources(&self) -> Result<Vec<SourceRecord>, CatalogError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, root_path, is_pin, covered_by, partially_indexed, last_refreshed
             FROM sources ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, root_path, is_pin, covered_by, partially_indexed, last_refreshed) = row?;
            let parsed_time = last_refreshed
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.with_timezone(&Utc));
            out.push(SourceRecord {
                id,
                root_path: PathBuf::from(root_path),
                is_pin: is_pin != 0,
                covered_by: covered_by.map(PathBuf::from),
                partially_indexed: partially_indexed != 0,
                last_refreshed: parsed_time,
            });
        }
        Ok(out)
    }

    fn get_source_by_path(&self, root: &Path) -> Result<Option<SourceRecord>, CatalogError> {
        let root_str = root.to_string_lossy().to_string();
        let row = self
            .conn
            .query_row(
                "SELECT id, root_path, is_pin, covered_by, partially_indexed, last_refreshed
                 FROM sources WHERE root_path = ?1",
                params![root_str],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(id, root_path, is_pin, covered_by, partially_indexed, last_refreshed)| {
                let parsed_time = last_refreshed
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.with_timezone(&Utc));
                SourceRecord {
                    id,
                    root_path: PathBuf::from(root_path),
                    is_pin: is_pin != 0,
                    covered_by: covered_by.map(PathBuf::from),
                    partially_indexed: partially_indexed != 0,
                    last_refreshed: parsed_time,
                }
            },
        ))
    }

    fn tags_for_document(&self, document_id: i64) -> Result<Vec<String>, CatalogError> {
        let mut stmt = self.conn.prepare(
            "SELECT tag_name FROM document_tags WHERE document_id = ?1 ORDER BY tag_name",
        )?;
        let rows = stmt
            .query_map(params![document_id], |row| row.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows)
    }

    pub fn update_check_status(
        &mut self,
        path: &Path,
        sha256: &str,
        status: &CheckStatus,
    ) -> Result<(), CatalogError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let path_str = canonical.to_string_lossy().to_string();
        let status_json = serde_json::to_string(status)?;
        self.conn.execute(
            "UPDATE documents SET check_status_json = ?1, last_checked_sha256 = ?2 WHERE path = ?3",
            params![status_json, sha256, path_str],
        )?;
        Ok(())
    }

    pub fn get_document_by_path(
        &self,
        path: &Path,
    ) -> Result<Option<DocumentRecord>, CatalogError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let path_str = canonical.to_string_lossy().to_string();
        let row = self
            .conn
            .query_row(
                "SELECT id, path, name, format, size_bytes, modified_epoch_secs, check_status_json, last_checked_sha256
                 FROM documents WHERE path = ?1",
                params![path_str],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, Option<String>>(7)?,
                    ))
                },
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some((id, path, name, format_json, size_bytes, modified, status_json, sha)) => {
                let format: DocumentFormat = serde_json::from_str(&format_json)?;
                let check_status: CheckStatus = serde_json::from_str(&status_json)?;
                let tags = self.tags_for_document(id)?;
                Ok(Some(DocumentRecord {
                    id,
                    path: PathBuf::from(path),
                    name,
                    format,
                    size_bytes: size_bytes as u64,
                    modified_epoch_secs: modified,
                    check_status,
                    last_checked_sha256: sha,
                    tags,
                }))
            }
        }
    }
}
