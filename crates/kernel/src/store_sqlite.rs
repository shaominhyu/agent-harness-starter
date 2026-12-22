use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use harness_contracts::{
    DomainError, SessionEvent, SessionEventPayload, SessionState, SessionSummary,
    fold_session_state,
};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::ports::{EventStore, now_unix_ms};

/// Append-only SQLite Event Store (WAL mode) implementing crash-resilient Event Sourcing & Session Forking.
#[derive(Clone)]
pub struct SqliteEventStore {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteEventStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DomainError> {
        let conn = Connection::open(path).map_err(map_sql_err)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn in_memory() -> Result<Self, DomainError> {
        let conn = Connection::open_in_memory().map_err(map_sql_err)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), DomainError> {
        let conn = self.lock_conn()?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS sessions (
                 session_id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 parent_session_id TEXT,
                 forked_at_seq INTEGER,
                 created_at_ms INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS session_events (
                 session_id TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 timestamp_ms INTEGER NOT NULL,
                 payload_json TEXT NOT NULL,
                 PRIMARY KEY (session_id, seq),
                 FOREIGN KEY (session_id) REFERENCES sessions(session_id) ON DELETE CASCADE
             );",
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DomainError> {
        self.conn.lock().map_err(|_| DomainError::Permanent {
            code: "STORE_MUTEX_POISONED".to_string(),
            message: "SQLite connection mutex was poisoned".to_string(),
        })
    }
}

impl EventStore for SqliteEventStore {
    fn create_session(
        &self,
        title: &str,
        parent: Option<(&str, i64)>,
    ) -> Result<SessionSummary, DomainError> {
        let session_id = format!("sess_{}", Uuid::new_v4().simple());
        let created_at_ms = now_unix_ms();
        let parent_id = parent.map(|(p, _)| p.to_string());
        let forked_seq = parent.map(|(_, s)| s);

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO sessions (session_id, title, parent_session_id, forked_at_seq, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, title, parent_id, forked_seq, created_at_ms],
        )
        .map_err(map_sql_err)?;

        Ok(SessionSummary {
            session_id,
            title: title.to_string(),
            parent_session_id: parent_id,
            forked_at_seq: forked_seq,
            created_at_ms,
            state: SessionState::Idle,
            last_seq: 0,
        })
    }

    fn get_session(&self, session_id: &str) -> Result<SessionSummary, DomainError> {
        let (title, parent_session_id, forked_at_seq, created_at_ms) = {
            let conn = self.lock_conn()?;
            conn.query_row(
                "SELECT title, parent_session_id, forked_at_seq, created_at_ms
                 FROM sessions WHERE session_id = ?1",
                params![session_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(map_sql_err)?
            .ok_or_else(|| DomainError::NotFound {
                resource: "session".to_string(),
                id: session_id.to_string(),
            })?
        };

        let events = self.load_events(session_id, 0)?;
        let last_seq = events.last().map_or(0, |e| e.seq);
        let state = fold_session_state(&events);

        Ok(SessionSummary {
            session_id: session_id.to_string(),
            title,
            parent_session_id,
            forked_at_seq,
            created_at_ms,
            state,
            last_seq,
        })
    }

    fn list_sessions(&self) -> Result<Vec<SessionSummary>, DomainError> {
        let ids: Vec<String> = {
            let conn = self.lock_conn()?;
            let mut stmt = conn
                .prepare("SELECT session_id FROM sessions ORDER BY created_at_ms DESC")
                .map_err(map_sql_err)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(map_sql_err)?;
            let mut collected = Vec::new();
            for row in rows {
                collected.push(row.map_err(map_sql_err)?);
            }
            collected
        };

        let mut summaries = Vec::with_capacity(ids.len());
        for id in ids {
            summaries.push(self.get_session(&id)?);
        }
        Ok(summaries)
    }

    fn append_event(
        &self,
        session_id: &str,
        payload: SessionEventPayload,
    ) -> Result<SessionEvent, DomainError> {
        let payload_json =
            serde_json::to_string(&payload).map_err(|err| DomainError::Permanent {
                code: "EVENT_SERIALIZE_ERROR".to_string(),
                message: err.to_string(),
            })?;
        let timestamp_ms = now_unix_ms();
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(map_sql_err)?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM sessions WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        if exists.is_none() {
            return Err(DomainError::NotFound {
                resource: "session".to_string(),
                id: session_id.to_string(),
            });
        }

        let next_seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM session_events WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(map_sql_err)?;

        tx.execute(
            "INSERT INTO session_events (session_id, seq, timestamp_ms, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, next_seq, timestamp_ms, payload_json],
        )
        .map_err(map_sql_err)?;
        tx.commit().map_err(map_sql_err)?;

        Ok(SessionEvent {
            seq: next_seq,
            session_id: session_id.to_string(),
            timestamp_ms,
            payload,
        })
    }

    fn load_events(
        &self,
        session_id: &str,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, DomainError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT seq, timestamp_ms, payload_json
                 FROM session_events
                 WHERE session_id = ?1 AND seq > ?2
                 ORDER BY seq ASC",
            )
            .map_err(map_sql_err)?;
        let rows = stmt
            .query_map(params![session_id, after_seq], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(map_sql_err)?;

        let mut events = Vec::new();
        for row in rows {
            let (seq, timestamp_ms, raw_json) = row.map_err(map_sql_err)?;
            let payload: SessionEventPayload =
                serde_json::from_str(&raw_json).map_err(|err| DomainError::Permanent {
                    code: "EVENT_DESERIALIZE_ERROR".to_string(),
                    message: err.to_string(),
                })?;
            events.push(SessionEvent {
                seq,
                session_id: session_id.to_string(),
                timestamp_ms,
                payload,
            });
        }
        Ok(events)
    }

    fn fork_session(
        &self,
        source_session_id: &str,
        up_to_seq: i64,
    ) -> Result<SessionSummary, DomainError> {
        let source = self.get_session(source_session_id)?;
        let source_events: Vec<SessionEvent> = self
            .load_events(source_session_id, 0)?
            .into_iter()
            .filter(|e| e.seq <= up_to_seq)
            .collect();

        let fork_title = format!("{} (fork @{up_to_seq})", source.title);
        let created = self.create_session(&fork_title, Some((source_session_id, up_to_seq)))?;
        for ev in source_events {
            self.append_event(&created.session_id, ev.payload)?;
        }
        self.append_event(
            &created.session_id,
            SessionEventPayload::SessionForked {
                parent_session_id: source_session_id.to_string(),
                forked_at_seq: up_to_seq,
            },
        )?;
        self.get_session(&created.session_id)
    }
}

fn map_sql_err(err: rusqlite::Error) -> DomainError {
    DomainError::Permanent {
        code: "SQLITE_STORAGE_ERROR".to_string(),
        message: err.to_string(),
    }
}
