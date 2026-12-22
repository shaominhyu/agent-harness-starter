use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use harness_contracts::{
    DomainError, SessionEvent, SessionEventPayload, SessionSummary, ToolDefinitionDto,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmToolCall {
    pub call_id: String,
    pub tool_name: String,
    pub arguments_json: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmDecision {
    Respond { content: String },
    InvokeTool(LlmToolCall),
}

/// Port for append-only Event Sourcing persistence (SQLite for local-first/CI, Postgres for SaaS).
pub trait EventStore: Send + Sync + 'static {
    fn create_session(
        &self,
        title: &str,
        parent: Option<(&str, i64)>,
    ) -> Result<SessionSummary, DomainError>;

    fn get_session(&self, session_id: &str) -> Result<SessionSummary, DomainError>;

    fn list_sessions(&self) -> Result<Vec<SessionSummary>, DomainError>;

    fn append_event(
        &self,
        session_id: &str,
        payload: SessionEventPayload,
    ) -> Result<SessionEvent, DomainError>;

    fn load_events(
        &self,
        session_id: &str,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, DomainError>;

    fn fork_session(
        &self,
        source_session_id: &str,
        up_to_seq: i64,
    ) -> Result<SessionSummary, DomainError>;
}

/// Port for LLM reasoning adapters (Cassette deterministic replay or real HTTP providers).
#[async_trait]
pub trait LlmProvider: Send + Sync + 'static {
    fn provider_name(&self) -> &'static str;

    async fn decide(
        &self,
        events: &[SessionEvent],
        tools: &[ToolDefinitionDto],
    ) -> Result<LlmDecision, DomainError>;
}

#[must_use]
pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
