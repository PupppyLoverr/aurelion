use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub id: i64,
    pub kind: String,
    pub content: String,
    pub importance: u8,
}

#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("memory content cannot be empty")]
    EmptyContent,
    #[error("importance must be between 0 and 100")]
    InvalidImportance,
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}

pub struct MemoryStore {
    connection: Connection,
}

impl MemoryStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MemoryError> {
        let connection = Connection::open(path)?;
        Self::initialize(connection)
    }

    pub fn in_memory() -> Result<Self, MemoryError> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(connection: Connection) -> Result<Self, MemoryError> {
        connection.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS memories (
                id INTEGER PRIMARY KEY,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                importance INTEGER NOT NULL CHECK (importance BETWEEN 0 AND 100),
                created_at INTEGER NOT NULL DEFAULT (unixepoch()),
                last_used_at INTEGER NOT NULL DEFAULT (unixepoch()),
                use_count INTEGER NOT NULL DEFAULT 0
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(
                kind,
                content,
                content='memories',
                content_rowid='id'
            );
            CREATE TRIGGER IF NOT EXISTS memories_ai AFTER INSERT ON memories BEGIN
                INSERT INTO memory_fts(rowid, kind, content)
                VALUES (new.id, new.kind, new.content);
            END;
            CREATE TRIGGER IF NOT EXISTS memories_ad AFTER DELETE ON memories BEGIN
                INSERT INTO memory_fts(memory_fts, rowid, kind, content)
                VALUES ('delete', old.id, old.kind, old.content);
            END;
            CREATE TRIGGER IF NOT EXISTS memories_au AFTER UPDATE ON memories BEGIN
                INSERT INTO memory_fts(memory_fts, rowid, kind, content)
                VALUES ('delete', old.id, old.kind, old.content);
                INSERT INTO memory_fts(rowid, kind, content)
                VALUES (new.id, new.kind, new.content);
            END;
            CREATE TABLE IF NOT EXISTS workflow_observations (
                fingerprint TEXT PRIMARY KEY,
                occurrences INTEGER NOT NULL DEFAULT 1,
                last_seen_at INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS compiled_macros (
                name TEXT PRIMARY KEY,
                fingerprint TEXT NOT NULL UNIQUE,
                plan_json TEXT NOT NULL,
                created_at INTEGER NOT NULL DEFAULT (unixepoch())
            );
            ",
        )?;
        Ok(Self { connection })
    }

    pub fn remember(&self, kind: &str, content: &str, importance: u8) -> Result<i64, MemoryError> {
        if content.trim().is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        if importance > 100 {
            return Err(MemoryError::InvalidImportance);
        }
        self.connection.execute(
            "INSERT INTO memories(kind, content, importance) VALUES (?1, ?2, ?3)",
            params![kind.trim(), content.trim(), importance],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Memory>, MemoryError> {
        if query.trim().is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let mut statement = self.connection.prepare(
            "
            SELECT m.id, m.kind, m.content, m.importance
            FROM memory_fts f
            JOIN memories m ON m.id = f.rowid
            WHERE memory_fts MATCH ?1
            ORDER BY bm25(memory_fts), m.importance DESC
            LIMIT ?2
            ",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = statement.query_map(params![query, limit], |row| {
            Ok(Memory {
                id: row.get(0)?,
                kind: row.get(1)?,
                content: row.get(2)?,
                importance: row.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn record_workflow(&self, fingerprint: &str) -> Result<u32, MemoryError> {
        if fingerprint.trim().is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        self.connection.execute(
            "
            INSERT INTO workflow_observations(fingerprint) VALUES (?1)
            ON CONFLICT(fingerprint) DO UPDATE SET
                occurrences = occurrences + 1,
                last_seen_at = unixepoch()
            ",
            [fingerprint],
        )?;
        self.connection
            .query_row(
                "SELECT occurrences FROM workflow_observations WHERE fingerprint = ?1",
                [fingerprint],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(MemoryError::EmptyContent)
    }

    pub fn save_macro(
        &self,
        name: &str,
        fingerprint: &str,
        plan_json: &str,
    ) -> Result<(), MemoryError> {
        if name.trim().is_empty() || fingerprint.trim().is_empty() || plan_json.trim().is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        self.connection.execute(
            "
            INSERT INTO compiled_macros(name, fingerprint, plan_json)
            VALUES (?1, ?2, ?3)
            ON CONFLICT(name) DO UPDATE SET
                fingerprint = excluded.fingerprint,
                plan_json = excluded.plan_json
            ",
            params![name.trim(), fingerprint.trim(), plan_json.trim()],
        )?;
        Ok(())
    }

    pub fn load_macro(&self, name: &str) -> Result<Option<String>, MemoryError> {
        self.connection
            .query_row(
                "SELECT plan_json FROM compiled_macros WHERE name = ?1",
                [name.trim()],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_local_fts_memory() {
        let store = MemoryStore::in_memory().unwrap();
        store
            .remember(
                "preference",
                "Use Ghost Mode for background browser work",
                90,
            )
            .unwrap();
        store
            .remember("task", "Ship the Linux installer", 60)
            .unwrap();
        let results = store.search("Ghost", 5).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, "preference");
    }

    #[test]
    fn repeated_workflows_can_trigger_macro_compilation() {
        let store = MemoryStore::in_memory().unwrap();
        assert_eq!(store.record_workflow("open-mail-and-triage").unwrap(), 1);
        assert_eq!(store.record_workflow("open-mail-and-triage").unwrap(), 2);
        assert_eq!(store.record_workflow("open-mail-and-triage").unwrap(), 3);
        store
            .save_macro(
                "triage-mail",
                "open-mail-and-triage",
                r#"{"actions":[{"kind":"open","target":"Mail"}]}"#,
            )
            .unwrap();
        let loaded = store.load_macro("triage-mail").unwrap().unwrap();
        assert!(loaded.contains("Mail"));
    }
}
