use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;
use crate::error::CoreError;
use crate::history::SessionHistoryEntry;

/// Query parameters for cross-agent SQLite FTS5 session search.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionSearchQuery {
    pub text: Option<String>,
    pub agent_id: Option<AgentId>,
    pub project_name: Option<String>,
    pub limit: usize,
    pub offset: usize,
}

/// Cross-agent full-text session index backed by SQLite FTS5.
///
/// Stage 2A provides the initialized schema and connection contract;
/// Stage 2B populates incremental ingestion, snippet highlighting, and ranking.
pub struct SessionIndex {
    conn: Connection,
}

impl SessionIndex {
    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let index = Self { conn };
        index.init_schema()?;
        Ok(index)
    }

    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let index = Self { conn };
        index.init_schema()?;
        Ok(index)
    }

    fn init_schema(&self) -> Result<(), CoreError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                cwd TEXT NOT NULL,
                project_name TEXT NOT NULL,
                title TEXT NOT NULL,
                snippet TEXT,
                model TEXT,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                cache_write_tokens INTEGER NOT NULL DEFAULT 0,
                reasoning_tokens INTEGER NOT NULL DEFAULT 0,
                cost_usd REAL,
                message_count INTEGER NOT NULL DEFAULT 0,
                started_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                source_path TEXT NOT NULL,
                resumable INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (agent_id, id)
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
                id UNINDEXED,
                agent_id UNINDEXED,
                project_name,
                title,
                body,
                tokenize='unicode61'
            );
            ",
        )?;
        Ok(())
    }

    /// Upserts a batch of historical sessions (stubbed for Stage 2B full FTS body indexing).
    pub fn upsert_entries(&mut self, entries: &[SessionHistoryEntry]) -> Result<usize, CoreError> {
        let tx = self.conn.transaction()?;
        for entry in entries {
            tx.execute(
                "INSERT OR REPLACE INTO sessions (
                    id, agent_id, cwd, project_name, title, snippet, model,
                    input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens,
                    cost_usd, message_count, started_at, updated_at, source_path, resumable
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                rusqlite::params![
                    entry.id,
                    entry.agent_id.as_str(),
                    entry.cwd,
                    entry.project_name,
                    entry.title,
                    entry.snippet,
                    entry.model,
                    entry.tokens.input_tokens as i64,
                    entry.tokens.output_tokens as i64,
                    entry.tokens.cache_read_tokens as i64,
                    entry.tokens.cache_write_tokens as i64,
                    entry.tokens.reasoning_tokens as i64,
                    entry.cost_usd,
                    entry.message_count as i64,
                    entry.started_at.to_rfc3339(),
                    entry.updated_at.to_rfc3339(),
                    entry.source_path,
                    if entry.resumable { 1 } else { 0 },
                ],
            )?;
        }
        tx.commit()?;
        Ok(entries.len())
    }

    /// Searches indexed sessions; returns empty list until populated.
    pub fn search(&self, query: &SessionSearchQuery) -> Result<Vec<SessionHistoryEntry>, CoreError> {
        let _ = query;
        Ok(Vec::new())
    }

    pub fn total_count(&self) -> Result<usize, CoreError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }
}
