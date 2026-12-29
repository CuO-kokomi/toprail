use std::collections::HashSet;
use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;
use crate::error::CoreError;
use crate::history::SessionHistoryEntry;
use crate::usage::TokenTotals;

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

/// Full session payload for incremental mtime-aware FTS5 ingestion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct IndexableSession {
    pub entry: SessionHistoryEntry,
    pub first_message: Option<String>,
    pub body: String,
    pub git_branch: Option<String>,
    /// Source file mtime in Unix seconds (`0` disables skip-unchanged optimization).
    pub source_mtime: i64,
}

/// Cross-agent full-text session index backed by SQLite FTS5 with BM25 ranking
/// and mtime-based incremental indexing/pruning.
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
            PRAGMA synchronous = NORMAL;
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
                git_branch TEXT,
                first_message TEXT,
                source_mtime INTEGER NOT NULL DEFAULT 0,
                indexed_at TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (agent_id, id)
            );
            CREATE INDEX IF NOT EXISTS idx_sessions_updated_at
                ON sessions (updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_sessions_agent_project
                ON sessions (agent_id, project_name);
            ",
        )?;

        // Migrate older Stage 2A tables seamlessly if columns are missing.
        self.ensure_column("sessions", "git_branch", "TEXT")?;
        self.ensure_column("sessions", "first_message", "TEXT")?;
        self.ensure_column("sessions", "source_mtime", "INTEGER NOT NULL DEFAULT 0")?;
        self.ensure_column("sessions", "indexed_at", "TEXT NOT NULL DEFAULT ''")?;

        // Ensure `sessions_fts` has all indexed fields (`title`, `first_message`, `body`, `cwd`, `git_branch`).
        let mut fts_cols = HashSet::new();
        {
            let mut stmt = self.conn.prepare("PRAGMA table_info(sessions_fts)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for name in rows.flatten() {
                fts_cols.insert(name);
            }
        }
        let fts_needs_rebuild = !fts_cols.is_empty()
            && (!fts_cols.contains("cwd")
                || !fts_cols.contains("git_branch")
                || !fts_cols.contains("first_message"));
        if fts_needs_rebuild {
            self.conn.execute("DROP TABLE IF EXISTS sessions_fts", [])?;
        }

        self.conn.execute_batch(
            "
            CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
                id UNINDEXED,
                agent_id UNINDEXED,
                project_name,
                cwd,
                git_branch,
                title,
                first_message,
                body,
                tokenize='unicode61 remove_diacritics 2'
            );
            ",
        )?;

        Ok(())
    }

    fn ensure_column(&self, table: &str, col: &str, def: &str) -> Result<(), CoreError> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let exists = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .flatten()
            .any(|c| c == col);
        if !exists {
            self.conn
                .execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {def}"), [])?;
        }
        Ok(())
    }

    /// Checks whether `(agent_id, session_id)` needs indexing based on file modification time.
    pub fn needs_reindex(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        source_mtime: i64,
    ) -> Result<bool, CoreError> {
        if source_mtime <= 0 {
            return Ok(true);
        }
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT source_mtime FROM sessions WHERE agent_id = ?1 AND id = ?2",
                params![agent_id.as_str(), session_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(existing != Some(source_mtime))
    }

    /// Incrementally upserts full [`IndexableSession`] records, skipping unchanged files by mtime.
    ///
    /// Returns the number of entries actually written or updated.
    pub fn upsert_indexable(&mut self, items: &[IndexableSession]) -> Result<usize, CoreError> {
        let now_str = Utc::now().to_rfc3339();
        let tx = self.conn.transaction()?;
        let mut written = 0usize;

        for item in items {
            let entry = &item.entry;
            let agent_str = entry.agent_id.as_str();

            if item.source_mtime > 0 {
                let existing_mtime: Option<i64> = tx
                    .query_row(
                        "SELECT source_mtime FROM sessions WHERE agent_id = ?1 AND id = ?2",
                        params![agent_str, entry.id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if existing_mtime == Some(item.source_mtime) {
                    continue;
                }
            }

            tx.execute(
                "INSERT OR REPLACE INTO sessions (
                    id, agent_id, cwd, project_name, title, snippet, model,
                    input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens,
                    cost_usd, message_count, started_at, updated_at, source_path, resumable,
                    git_branch, first_message, source_mtime, indexed_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
                params![
                    entry.id,
                    agent_str,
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
                    item.git_branch,
                    item.first_message,
                    item.source_mtime,
                    now_str,
                ],
            )?;

            tx.execute(
                "DELETE FROM sessions_fts WHERE agent_id = ?1 AND id = ?2",
                params![agent_str, entry.id],
            )?;
            tx.execute(
                "INSERT INTO sessions_fts (
                    id, agent_id, project_name, cwd, git_branch, title, first_message, body
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    entry.id,
                    agent_str,
                    entry.project_name,
                    entry.cwd,
                    item.git_branch.as_deref().unwrap_or(""),
                    entry.title,
                    item.first_message.as_deref().unwrap_or(""),
                    item.body,
                ],
            )?;
            written += 1;
        }

        tx.commit()?;
        Ok(written)
    }

    /// Upserts a batch of [`SessionHistoryEntry`] items into both `sessions` and `sessions_fts`.
    pub fn upsert_entries(&mut self, entries: &[SessionHistoryEntry]) -> Result<usize, CoreError> {
        let items: Vec<IndexableSession> = entries
            .iter()
            .cloned()
            .map(|entry| {
                let body = entry.snippet.clone().unwrap_or_default();
                let first_message = entry.snippet.clone();
                IndexableSession {
                    entry,
                    first_message,
                    body,
                    git_branch: None,
                    source_mtime: 0,
                }
            })
            .collect();
        self.upsert_indexable(&items)
    }

    /// Deletes a single session from both `sessions` and `sessions_fts`.
    pub fn delete_session(
        &mut self,
        agent_id: &AgentId,
        session_id: &str,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.transaction()?;
        let affected = tx.execute(
            "DELETE FROM sessions WHERE agent_id = ?1 AND id = ?2",
            params![agent_id.as_str(), session_id],
        )?;
        tx.execute(
            "DELETE FROM sessions_fts WHERE agent_id = ?1 AND id = ?2",
            params![agent_id.as_str(), session_id],
        )?;
        tx.commit()?;
        Ok(affected > 0)
    }

    /// Prunes indexed rows whose `source_path` no longer exists on disk.
    pub fn prune_missing_files(&mut self, agent_id: Option<&AgentId>) -> Result<usize, CoreError> {
        let candidates: Vec<(String, String, String)> = {
            let mut sql = String::from("SELECT agent_id, id, source_path FROM sessions");
            let mut sql_params: Vec<SqlValue> = Vec::new();
            if let Some(agent) = agent_id {
                sql.push_str(" WHERE agent_id = ?1");
                sql_params.push(SqlValue::Text(agent.as_str().to_string()));
            }
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            rows.flatten().collect()
        };

        let missing: Vec<(String, String)> = candidates
            .into_iter()
            .filter(|(_, _, path)| !path.is_empty() && !Path::new(path).exists())
            .map(|(agent, id, _)| (agent, id))
            .collect();

        if missing.is_empty() {
            return Ok(0);
        }

        let tx = self.conn.transaction()?;
        for (agent, id) in &missing {
            tx.execute(
                "DELETE FROM sessions WHERE agent_id = ?1 AND id = ?2",
                params![agent, id],
            )?;
            tx.execute(
                "DELETE FROM sessions_fts WHERE agent_id = ?1 AND id = ?2",
                params![agent, id],
            )?;
        }
        tx.commit()?;
        Ok(missing.len())
    }

    /// Removes indexed entries for `agent_id` whose IDs are not present in `keep_ids`.
    pub fn prune_stale_ids(
        &mut self,
        agent_id: &AgentId,
        keep_ids: &HashSet<String>,
    ) -> Result<usize, CoreError> {
        let existing_ids: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM sessions WHERE agent_id = ?1")?;
            let rows = stmt.query_map(params![agent_id.as_str()], |row| row.get::<_, String>(0))?;
            rows.flatten().collect()
        };

        let to_remove: Vec<String> = existing_ids
            .into_iter()
            .filter(|id| !keep_ids.contains(id))
            .collect();

        if to_remove.is_empty() {
            return Ok(0);
        }

        let tx = self.conn.transaction()?;
        for id in &to_remove {
            tx.execute(
                "DELETE FROM sessions WHERE agent_id = ?1 AND id = ?2",
                params![agent_id.as_str(), id],
            )?;
            tx.execute(
                "DELETE FROM sessions_fts WHERE agent_id = ?1 AND id = ?2",
                params![agent_id.as_str(), id],
            )?;
        }
        tx.commit()?;
        Ok(to_remove.len())
    }

    /// Full-text BM25 search across `title`, `first_message`, `body`, `cwd`, `git_branch`,
    /// and `project_name`, with optional `agent_id` and `project_name` filters.
    pub fn search(
        &self,
        query: &SessionSearchQuery,
    ) -> Result<Vec<SessionHistoryEntry>, CoreError> {
        let limit = if query.limit == 0 { 50 } else { query.limit } as i64;
        let offset = query.offset as i64;

        let fts_match = query.text.as_deref().and_then(build_fts5_query);

        let mut sql_params: Vec<SqlValue> = Vec::new();

        if let Some(match_expr) = fts_match {
            // Weighted BM25 across FTS columns:
            // (id UNINDEXED, agent_id UNINDEXED, project_name=2.0, cwd=1.5, git_branch=1.5,
            //  title=4.0, first_message=2.5, body=1.0)
            let mut sql = String::from(
                "SELECT
                    s.id, s.agent_id, s.cwd, s.project_name, s.title,
                    COALESCE(NULLIF(snippet(sessions_fts, 7, '', '', '…', 18), ''), s.snippet) AS snippet,
                    s.model, s.input_tokens, s.output_tokens, s.cache_read_tokens,
                    s.cache_write_tokens, s.reasoning_tokens, s.cost_usd, s.message_count,
                    s.started_at, s.updated_at, s.source_path, s.resumable
                 FROM sessions_fts
                 JOIN sessions s
                   ON s.id = sessions_fts.id AND s.agent_id = sessions_fts.agent_id
                 WHERE sessions_fts MATCH ?1",
            );
            sql_params.push(SqlValue::Text(match_expr));

            if let Some(agent) = &query.agent_id {
                let idx = sql_params.len() + 1;
                sql.push_str(&format!(" AND s.agent_id = ?{idx}"));
                sql_params.push(SqlValue::Text(agent.as_str().to_string()));
            }
            if let Some(project) = &query.project_name {
                let trimmed = project.trim();
                if !trimmed.is_empty() {
                    let idx = sql_params.len() + 1;
                    sql.push_str(&format!(" AND lower(s.project_name) = lower(?{idx})"));
                    sql_params.push(SqlValue::Text(trimmed.to_string()));
                }
            }

            let lim_idx = sql_params.len() + 1;
            let off_idx = sql_params.len() + 2;
            sql.push_str(&format!(
                " ORDER BY bm25(sessions_fts, 0.0, 0.0, 2.0, 1.5, 1.5, 4.0, 2.5, 1.0) ASC, s.updated_at DESC
                  LIMIT ?{lim_idx} OFFSET ?{off_idx}"
            ));
            sql_params.push(SqlValue::Integer(limit));
            sql_params.push(SqlValue::Integer(offset));

            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), map_session_row)?;
            return Ok(rows.collect::<Result<Vec<_>, _>>()?);
        }

        // No search text -> recent sessions ordered by `updated_at DESC`.
        let mut sql = String::from(
            "SELECT
                id, agent_id, cwd, project_name, title, snippet, model,
                input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                reasoning_tokens, cost_usd, message_count, started_at, updated_at,
                source_path, resumable
             FROM sessions
             WHERE 1 = 1",
        );

        if let Some(agent) = &query.agent_id {
            let idx = sql_params.len() + 1;
            sql.push_str(&format!(" AND agent_id = ?{idx}"));
            sql_params.push(SqlValue::Text(agent.as_str().to_string()));
        }
        if let Some(project) = &query.project_name {
            let trimmed = project.trim();
            if !trimmed.is_empty() {
                let idx = sql_params.len() + 1;
                sql.push_str(&format!(" AND lower(project_name) = lower(?{idx})"));
                sql_params.push(SqlValue::Text(trimmed.to_string()));
            }
        }

        let lim_idx = sql_params.len() + 1;
        let off_idx = sql_params.len() + 2;
        sql.push_str(&format!(
            " ORDER BY updated_at DESC LIMIT ?{lim_idx} OFFSET ?{off_idx}"
        ));
        sql_params.push(SqlValue::Integer(limit));
        sql_params.push(SqlValue::Integer(offset));

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), map_session_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Resolve a resume target directly, even beyond the recent page. Never
    /// guess if a legacy caller supplies an ID shared by different agents.
    pub fn by_id(
        &self,
        id: &str,
        agent: Option<&AgentId>,
    ) -> Result<Option<SessionHistoryEntry>, CoreError> {
        let mut stmt = self.conn.prepare("SELECT
            id,agent_id,cwd,project_name,title,snippet,model,input_tokens,output_tokens,cache_read_tokens,
            cache_write_tokens,reasoning_tokens,cost_usd,message_count,started_at,updated_at,source_path,resumable
            FROM sessions WHERE id=?1 AND (?2 IS NULL OR agent_id=?2) LIMIT 2")?;
        let mut rows = stmt.query_map(params![id, agent.map(AgentId::as_str)], map_session_row)?;
        let entry = rows.next().transpose()?;
        Ok(if rows.next().transpose()?.is_some() {
            None
        } else {
            entry
        })
    }

    pub fn total_count(&self) -> Result<usize, CoreError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }
}

fn map_session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionHistoryEntry> {
    let raw_agent: String = row.get(1)?;
    let agent_id = AgentId::from_str(&raw_agent).unwrap_or(AgentId::Custom(raw_agent));
    let started_raw: String = row.get(14)?;
    let updated_raw: String = row.get(15)?;
    let started_at = DateTime::parse_from_rfc3339(&started_raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    let updated_at = DateTime::parse_from_rfc3339(&updated_raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or(started_at);

    Ok(SessionHistoryEntry {
        id: row.get(0)?,
        agent_id,
        cwd: row.get(2)?,
        project_name: row.get(3)?,
        title: row.get(4)?,
        snippet: row.get(5)?,
        model: row.get(6)?,
        tokens: TokenTotals {
            input_tokens: row.get::<_, i64>(7)?.max(0) as u64,
            output_tokens: row.get::<_, i64>(8)?.max(0) as u64,
            cache_read_tokens: row.get::<_, i64>(9)?.max(0) as u64,
            cache_write_tokens: row.get::<_, i64>(10)?.max(0) as u64,
            reasoning_tokens: row.get::<_, i64>(11)?.max(0) as u64,
        },
        cost_usd: row.get(12)?,
        message_count: row.get::<_, i64>(13)?.max(0) as u32,
        started_at,
        updated_at,
        source_path: row.get(16)?,
        resumable: row.get::<_, i64>(17)? != 0,
    })
}

/// Converts arbitrary user input into a safe FTS5 `MATCH` expression with prefix search,
/// neutralizing FTS5 syntax characters (`"`, `*`, `:`, `-`, `(`, `)`, `^`, boolean keywords).
fn build_fts5_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();
    for part in raw.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        let escaped = token.replace('"', "\"\"");
        terms.push(format!("\"{escaped}\"*"));
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn make_entry(
        id: &str,
        agent_id: AgentId,
        project: &str,
        cwd: &str,
        title: &str,
        updated_at: DateTime<Utc>,
        source_path: &str,
    ) -> SessionHistoryEntry {
        SessionHistoryEntry {
            id: id.into(),
            agent_id,
            cwd: cwd.into(),
            project_name: project.into(),
            title: title.into(),
            snippet: Some(format!("Snippet for {title}")),
            model: Some("claude-sonnet-4-6".into()),
            tokens: TokenTotals {
                input_tokens: 1_000,
                output_tokens: 500,
                ..Default::default()
            },
            cost_usd: Some(0.01),
            message_count: 4,
            started_at: updated_at - Duration::minutes(5),
            updated_at,
            source_path: source_path.into(),
            resumable: true,
        }
    }

    #[test]
    fn fts5_bm25_search_ranks_title_over_body_and_filters_by_agent_and_project() {
        let mut idx = SessionIndex::open_in_memory().unwrap();
        let now = Utc::now();

        let items = vec![
            IndexableSession {
                entry: make_entry(
                    "s-body",
                    AgentId::ClaudeCode,
                    "toprail",
                    "/work/toprail",
                    "Refactor windowing layer",
                    now,
                    "/tmp/s-body.jsonl",
                ),
                first_message: Some("Investigate windowing glitches".into()),
                body: "We also noticed a websocket reconnect bug later.".into(),
                git_branch: Some("feat/window".into()),
                source_mtime: 100,
            },
            IndexableSession {
                entry: make_entry(
                    "s-title",
                    AgentId::Codex,
                    "toprail",
                    "/work/toprail",
                    "Fix websocket reconnect storm",
                    now - Duration::minutes(10),
                    "/tmp/s-title.jsonl",
                ),
                first_message: Some("Debug websocket reconnect loop".into()),
                body: "Added jittered exponential backoff.".into(),
                git_branch: Some("fix/ws-reconnect".into()),
                source_mtime: 200,
            },
            IndexableSession {
                entry: make_entry(
                    "s-branch",
                    AgentId::GeminiCli,
                    "payments",
                    "/work/payments-api",
                    "Stripe webhook handler",
                    now - Duration::minutes(20),
                    "/tmp/s-branch.json",
                ),
                first_message: Some("Implement idempotency keys".into()),
                body: "Verified signature header.".into(),
                git_branch: Some("feat/stripe-idempotency".into()),
                source_mtime: 300,
            },
        ];

        assert_eq!(idx.upsert_indexable(&items).unwrap(), 3);
        assert_eq!(idx.total_count().unwrap(), 3);

        // BM25 ranks `s-title` above `s-body` even though `s-body` is newer.
        let res = idx
            .search(&SessionSearchQuery {
                text: Some("websocket recon".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].id, "s-title");
        assert_eq!(res[1].id, "s-body");

        // Filter by agent_id
        let codex_only = idx
            .search(&SessionSearchQuery {
                text: Some("websocket".into()),
                agent_id: Some(AgentId::Codex),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(codex_only.len(), 1);
        assert_eq!(codex_only[0].id, "s-title");

        // Search across git_branch + cwd + punctuation safely
        let branch_hit = idx
            .search(&SessionSearchQuery {
                text: Some("feat/stripe-idempotency".into()),
                project_name: Some("payments".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(branch_hit.len(), 1);
        assert_eq!(branch_hit[0].id, "s-branch");
    }

    #[test]
    fn direct_lookup_reaches_old_sessions_and_never_guesses_the_agent() {
        let mut idx = SessionIndex::open_in_memory().unwrap();
        let now = Utc::now();
        let mut rows: Vec<_> = (1..=510)
            .map(|n| {
                make_entry(
                    &n.to_string(),
                    AgentId::Codex,
                    "test",
                    "/test",
                    "current",
                    now,
                    "/tmp/session.jsonl",
                )
            })
            .collect();
        rows.push(make_entry(
            "old",
            AgentId::Codex,
            "test",
            "/test",
            "first",
            now - Duration::days(3),
            "/tmp/first.jsonl",
        ));
        rows.push(make_entry(
            "old",
            AgentId::ClaudeCode,
            "test",
            "/test",
            "second",
            now - Duration::days(2),
            "/tmp/second.jsonl",
        ));
        idx.upsert_entries(&rows).unwrap();
        assert!(idx.by_id("old", None).unwrap().is_none());
        assert_eq!(
            idx.by_id("old", Some(&AgentId::Codex))
                .unwrap()
                .unwrap()
                .title,
            "first"
        );
        assert_eq!(
            idx.by_id("old", Some(&AgentId::ClaudeCode))
                .unwrap()
                .unwrap()
                .title,
            "second"
        );
        assert!(idx
            .by_id("old", Some(&AgentId::GeminiCli))
            .unwrap()
            .is_none());
        assert_eq!(idx.by_id("25", None).unwrap().unwrap().id, "25");
    }

    #[test]
    fn mtime_incremental_upsert_and_missing_file_pruning() {
        let tmp = std::env::temp_dir().join(format!("toprail-fts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f1 = tmp.join("a.jsonl");
        let f2 = tmp.join("b.jsonl");
        std::fs::write(&f1, "{}\n").unwrap();
        std::fs::write(&f2, "{}\n").unwrap();

        let mut idx = SessionIndex::open(&tmp.join("index.db")).unwrap();
        let now = Utc::now();

        let items = vec![
            IndexableSession {
                entry: make_entry(
                    "a",
                    AgentId::OpenCode,
                    "demo",
                    "/demo",
                    "Alpha session",
                    now,
                    &f1.to_string_lossy(),
                ),
                first_message: Some("Alpha".into()),
                body: "alpha body".into(),
                git_branch: None,
                source_mtime: 1000,
            },
            IndexableSession {
                entry: make_entry(
                    "b",
                    AgentId::Antigravity,
                    "demo",
                    "/demo",
                    "Beta session",
                    now,
                    &f2.to_string_lossy(),
                ),
                first_message: Some("Beta".into()),
                body: "beta body".into(),
                git_branch: None,
                source_mtime: 2000,
            },
        ];

        assert_eq!(idx.upsert_indexable(&items).unwrap(), 2);
        // Same mtime -> skipped completely (0 writes).
        assert_eq!(idx.upsert_indexable(&items).unwrap(), 0);
        assert!(!idx.needs_reindex(&AgentId::OpenCode, "a", 1000).unwrap());
        assert!(idx.needs_reindex(&AgentId::OpenCode, "a", 1001).unwrap());

        // Delete file f2 and prune.
        std::fs::remove_file(&f2).unwrap();
        assert_eq!(idx.prune_missing_files(None).unwrap(), 1);
        assert_eq!(idx.total_count().unwrap(), 1);

        // Verify FTS table was cleaned too.
        let hits = idx
            .search(&SessionSearchQuery {
                text: Some("beta".into()),
                ..Default::default()
            })
            .unwrap();
        assert!(hits.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fts5_indexes_and_filters_workbuddy_cursor_and_kiro_sessions() {
        let mut idx = SessionIndex::open_in_memory().unwrap();
        let now = Utc::now();

        let entries = vec![
            make_entry(
                "wb-1",
                AgentId::WorkBuddy,
                "alpha",
                "/work/alpha",
                "WorkBuddy quota sync",
                now,
                "/tmp/wb-1.jsonl",
            ),
            make_entry(
                "cur-1",
                AgentId::Cursor,
                "alpha",
                "/work/alpha",
                "Cursor composer refactor",
                now - Duration::minutes(2),
                "/tmp/cur-1.jsonl",
            ),
            make_entry(
                "kiro-1",
                AgentId::Kiro,
                "alpha",
                "/work/alpha",
                "Kiro specs generation",
                now - Duration::minutes(4),
                "/tmp/kiro-1.jsonl",
            ),
        ];

        assert_eq!(idx.upsert_entries(&entries).unwrap(), 3);
        for (agent, expected_id) in [
            (AgentId::WorkBuddy, "wb-1"),
            (AgentId::Cursor, "cur-1"),
            (AgentId::Kiro, "kiro-1"),
        ] {
            let res = idx
                .search(&SessionSearchQuery {
                    agent_id: Some(agent.clone()),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(res.len(), 1);
            assert_eq!(res[0].id, expected_id);
            assert_eq!(res[0].agent_id, agent);
        }
    }
}
