//! Tier 1: Pure Algebraic Contracts & Single Source of Truth DTOs.
//!
//! All types here derive both `ts_rs::TS` (frontend TypeScript bindings) and
//! `schemars::JsonSchema` where applicable. Physical rule: ZERO internal crate dependencies.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

/// Closed algebraic state machine for an Agent Session.
/// Illegal field combinations (e.g. `AwaitingApproval` without a `call_id`) cannot be represented.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Thinking,
    ExecutingTool {
        call_id: String,
        tool_name: String,
    },
    AwaitingApproval {
        call_id: String,
        tool_name: String,
        arguments_json: String,
        reason: String,
    },
    Completed,
    Failed {
        recoverable: bool,
        message: String,
    },
}

/// Inbound commands submitted by Thin Clients (Web, Desktop, CLI, or Automated Evaluators).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentCommand {
    SendMessage {
        content: String,
    },
    ApproveToolCall {
        call_id: String,
        approved: bool,
    },
    ForkSession {
        #[ts(type = "number")]
        from_seq: i64,
    },
    CancelRun,
}

/// Immutable domain event payloads stored in the append-only Event Log and streamed via SSE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEventPayload {
    UserMessageSubmitted {
        content: String,
    },
    AssistantMessageCompleted {
        content: String,
    },
    ToolCallRequested {
        call_id: String,
        tool_name: String,
        arguments_json: String,
        requires_approval: bool,
        reason: String,
    },
    ToolApprovalResolved {
        call_id: String,
        approved: bool,
    },
    ToolCallCompleted {
        call_id: String,
        tool_name: String,
        output_json: String,
        is_error: bool,
    },
    StateChanged {
        state: SessionState,
    },
    SessionForked {
        parent_session_id: String,
        #[ts(type = "number")]
        forked_at_seq: i64,
    },
}

/// Sequenced immutable event envelope supporting deterministic replay & SSE `after_seq` resumption.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct SessionEvent {
    #[ts(type = "number")]
    pub seq: i64,
    pub session_id: String,
    #[ts(type = "number")]
    pub timestamp_ms: i64,
    pub payload: SessionEventPayload,
}

/// Pure deterministic fold: reconstructs current `SessionState` solely from the immutable event log.
#[must_use]
pub fn fold_session_state(events: &[SessionEvent]) -> SessionState {
    for event in events.iter().rev() {
        if let SessionEventPayload::StateChanged { state } = &event.payload {
            return state.clone();
        }
    }
    SessionState::Idle
}

/// Explicit domain error taxonomy separating transient (auto-retryable) vs permanent failures.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "category", rename_all = "snake_case")]
pub enum DomainError {
    #[error("transient failure (retry after {retry_after_ms}ms): {message}")]
    Transient {
        #[ts(type = "number")]
        retry_after_ms: u64,
        message: String,
    },
    #[error("permanent error [{code}]: {message}")]
    Permanent { code: String, message: String },
    #[error("{resource} '{id}' not found")]
    NotFound { resource: String, id: String },
    #[error("state conflict: {message}")]
    Conflict { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct CreateSessionRequest {
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct SessionSummary {
    pub session_id: String,
    pub title: String,
    pub parent_session_id: Option<String>,
    #[ts(type = "number | null")]
    pub forked_at_seq: Option<i64>,
    #[ts(type = "number")]
    pub created_at_ms: i64,
    pub state: SessionState,
    #[ts(type = "number")]
    pub last_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct SessionSnapshot {
    pub summary: SessionSummary,
    pub events: Vec<SessionEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct CommandOutcome {
    pub accepted: bool,
    pub session_id: String,
    pub forked_session: Option<SessionSummary>,
    pub state: SessionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct ToolDefinitionDto {
    pub name: String,
    pub description: String,
    pub requires_approval: bool,
    pub parameters_schema_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct HealthResponse {
    pub status: String,
    pub llm_provider: String,
    pub registered_tools: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct ApiErrorBody {
    pub error: DomainError,
}
