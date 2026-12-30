//! Local transcription history backed by SQLite (bundled, no system dependency).
//!
//! The full [`Transcript`] document is stored as JSON, alongside indexed metadata
//! columns for fast listing and full-text search over the title and subtitle texts.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::Result;
use crate::types::{ContentMode, HistoryItem, HistoryStats, SourceKind, Transcript};

/// SQLite-backed history repository. Cheap to share behind an `Arc`.
pub struct HistoryStore {
    conn: Mutex<Connection>,
}

impl HistoryStore {
    /// Open (or create) the history database at `path`.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    /// In-memory database (used by tests and ephemeral CLI runs).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS transcripts (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                source_kind TEXT NOT NULL,
                language TEXT NOT NULL,
                target_language TEXT,
                translated INTEGER NOT NULL DEFAULT 0,
                bilingual INTEGER NOT NULL DEFAULT 0,
                duration_ms INTEGER NOT NULL DEFAULT 0,
                segment_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                media_path TEXT,
                plain_text TEXT NOT NULL DEFAULT '',
                translation_text TEXT NOT NULL DEFAULT '',
                data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_transcripts_updated ON transcripts(updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_transcripts_created ON transcripts(created_at DESC);
            "#,
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Insert or update a transcript.
    pub fn save(&self, transcript: &Transcript) -> Result<()> {
        let plain = transcript.plain_text(ContentMode::Source).to_lowercase();
        let translated = transcript
            .plain_text(ContentMode::Translation)
            .to_lowercase();
        let data = serde_json::to_string(transcript)?;
        let source_kind = match transcript.source_kind {
            SourceKind::File => "file",
            SourceKind::Live => "live",
        };
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        conn.execute(
            r#"INSERT INTO transcripts
                (id, title, source_kind, language, target_language, translated, bilingual, duration_ms,
                 segment_count, created_at, updated_at, media_path, plain_text, translation_text, data)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
               ON CONFLICT(id) DO UPDATE SET
                 title = excluded.title,
                 source_kind = excluded.source_kind,
                 language = excluded.language,
                 target_language = excluded.target_language,
                 translated = excluded.translated,
                 bilingual = excluded.bilingual,
                 duration_ms = excluded.duration_ms,
                 segment_count = excluded.segment_count,
                 updated_at = excluded.updated_at,
                 media_path = excluded.media_path,
                 plain_text = excluded.plain_text,
                 translation_text = excluded.translation_text,
                 data = excluded.data"#,
            params![
                transcript.id,
                transcript.title,
                source_kind,
                transcript.language,
                transcript.target_language,
                transcript.translated as i32,
                transcript.bilingual as i32,
                transcript.duration_ms as i64,
                transcript.segments.len() as i64,
                transcript.created_at,
                transcript.updated_at,
                transcript.media_path,
                plain,
                translated,
                data,
            ],
        )?;
        Ok(())
    }

    /// List history entries, newest updated first. `query` filters on title and transcript text.
    pub fn list(&self, query: Option<&str>) -> Result<Vec<HistoryItem>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let (sql, pattern) = match query.map(|q| q.trim()).filter(|q| !q.is_empty()) {
            Some(q) => {
                let escaped = q.to_lowercase().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
                (
                    "SELECT id, title, source_kind, language, target_language, translated, bilingual, duration_ms, segment_count, created_at, updated_at, media_path
                     FROM transcripts
                     WHERE title LIKE ?1 ESCAPE '\\' OR plain_text LIKE ?1 ESCAPE '\\' OR translation_text LIKE ?1 ESCAPE '\\'
                     ORDER BY updated_at DESC, created_at DESC",
                    Some(format!("%{escaped}%")),
                )
            }
            None => (
                "SELECT id, title, source_kind, language, target_language, translated, bilingual, duration_ms, segment_count, created_at, updated_at, media_path
                 FROM transcripts
                 ORDER BY updated_at DESC, created_at DESC",
                None,
            ),
        };
        let mut stmt = conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<HistoryItem> {
            let kind: String = row.get(2)?;
            let media_path: Option<String> = row.get(11)?;
            Ok(HistoryItem {
                id: row.get(0)?,
                title: row.get(1)?,
                source_kind: if kind == "live" {
                    SourceKind::Live
                } else {
                    SourceKind::File
                },
                language: row.get(3)?,
                target_language: row.get(4)?,
                translated: row.get::<_, i32>(5)? != 0,
                bilingual: row.get::<_, i32>(6)? != 0,
                duration_ms: row.get::<_, i64>(7)?.max(0) as u64,
                segment_count: row.get::<_, i64>(8)?.max(0) as usize,
                created_at: row.get(9)?,
                updated_at: row.get(10)?,
                has_media: media_path.as_ref().map(|p| !p.is_empty()).unwrap_or(false),
                media_path,
            })
        };
        let items = match pattern {
            Some(p) => stmt
                .query_map(params![p], map_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?,
            None => stmt
                .query_map([], map_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        };
        Ok(items)
    }

    /// Fetch a full transcript by id.
    pub fn get(&self, id: &str) -> Result<Option<Transcript>> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let data: Option<String> = conn
            .query_row(
                "SELECT data FROM transcripts WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        match data {
            Some(json) => Ok(Some(serde_json::from_str(&json)?)),
            None => Ok(None),
        }
    }

    /// Delete a transcript. Returns true when a row was removed.
    pub fn delete(&self, id: &str) -> Result<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let n = conn.execute("DELETE FROM transcripts WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    /// Remove every transcript from the history.
    pub fn clear(&self) -> Result<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let n = conn.execute("DELETE FROM transcripts", [])?;
        Ok(n)
    }

    /// Aggregate statistics for the history page.
    pub fn stats(&self) -> Result<HistoryStats> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let (total, total_duration, live, file): (i64, i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0),
                    COALESCE(SUM(CASE WHEN source_kind = 'live' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN source_kind = 'file' THEN 1 ELSE 0 END), 0)
             FROM transcripts",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        Ok(HistoryStats {
            total: total.max(0) as usize,
            total_duration_ms: total_duration.max(0) as u64,
            live_sessions: live.max(0) as usize,
            file_transcripts: file.max(0) as usize,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Segment;

    fn sample(title: &str, live: bool) -> Transcript {
        let mut t = Transcript::new(
            title,
            if live {
                SourceKind::Live
            } else {
                SourceKind::File
            },
            "fr",
        );
        let mut a = Segment::new(0, 1800, "Bonjour à tous.");
        a.translation = Some("Hello everyone.".into());
        let mut b = Segment::new(2000, 4200, "Bienvenue dans Kotoba Live.");
        b.translation = Some("Welcome to Kotoba Live.".into());
        t.segments = vec![a, b];
        t.translated = true;
        t.bilingual = true;
        t.target_language = Some("en".into());
        t.duration_ms = 4200;
        t
    }

    #[test]
    fn save_list_get_delete() {
        let store = HistoryStore::open_in_memory().unwrap();
        let mut t = sample("Démo française", false);
        store.save(&t).unwrap();
        let list = store.list(None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Démo française");
        assert_eq!(list[0].segment_count, 2);
        assert_eq!(list[0].source_kind, SourceKind::File);
        assert!(list[0].translated);
        let loaded = store.get(&t.id).unwrap().unwrap();
        assert_eq!(
            loaded.segments[1].translation.as_deref(),
            Some("Welcome to Kotoba Live.")
        );

        // Updating an existing row replaces it.
        t.title = "Démo mise à jour".into();
        t.touch();
        store.save(&t).unwrap();
        assert_eq!(store.list(None).unwrap().len(), 1);
        assert_eq!(store.get(&t.id).unwrap().unwrap().title, "Démo mise à jour");

        assert!(store.delete(&t.id).unwrap());
        assert!(!store.delete(&t.id).unwrap());
        assert!(store.get(&t.id).unwrap().is_none());
    }

    #[test]
    fn search_matches_title_source_and_translation() {
        let store = HistoryStore::open_in_memory().unwrap();
        let a = sample("Interview à Tokyo", true);
        let b = sample("Cours de cuisine", false);
        store.save(&a).unwrap();
        store.save(&b).unwrap();
        assert_eq!(store.list(Some("tokyo")).unwrap().len(), 1);
        assert_eq!(store.list(Some("cuisine")).unwrap()[0].id, b.id);
        // Matches translated text ("Welcome") even though source text is French.
        assert_eq!(store.list(Some("welcome")).unwrap().len(), 2);
        // Wildcards in user input are treated literally.
        assert_eq!(store.list(Some("%")).unwrap().len(), 0);
        assert_eq!(store.list(Some("  ")).unwrap().len(), 2);
    }

    #[test]
    fn stats_aggregate_by_kind() {
        let store = HistoryStore::open_in_memory().unwrap();
        assert_eq!(store.stats().unwrap().total, 0);
        let a = sample("Live", true);
        let b = sample("File", false);
        let c = sample("Live 2", true);
        store.save(&a).unwrap();
        store.save(&b).unwrap();
        store.save(&c).unwrap();
        let s = store.stats().unwrap();
        assert_eq!(s.total, 3);
        assert_eq!(s.live_sessions, 2);
        assert_eq!(s.file_transcripts, 1);
        assert_eq!(s.total_duration_ms, 12_600);
        assert_eq!(store.clear().unwrap(), 3);
        assert_eq!(store.stats().unwrap().total, 0);
    }

    #[test]
    fn persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("history.sqlite");
        let id;
        {
            let store = HistoryStore::open(&path).unwrap();
            let t = sample("Persistant", false);
            id = t.id.clone();
            store.save(&t).unwrap();
        }
        let reopened = HistoryStore::open(&path).unwrap();
        assert!(reopened.get(&id).unwrap().is_some());
    }
}
