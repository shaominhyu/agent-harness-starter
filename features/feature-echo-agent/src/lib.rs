//! Tier 3 Golden Slice: `feature-echo-agent`.
//!
//! Specification: `specs/001-golden-echo-agent/spec.md`
//! Demonstrates zero-cross-feature isolation, compile-time JSON Schema derivation,
//! read-only vs human-approval-gated tools, and deterministic Cassette verification.

use harness_contracts::DomainError;
use harness_kernel::{CassetteRule, ToolRegistry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InspectMetricsInput {
    /// Target subsystem scope to inspect (e.g. "workspace", "runtime", "storage").
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InspectMetricsOutput {
    pub scope: String,
    pub status: String,
    pub active_guardrails: Vec<String>,
    pub event_sourcing_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GuardedActionInput {
    /// Target environment or resource identifier.
    pub target: String,
    /// Concrete mutation operation requested by the agent.
    pub operation: String,
    /// Human-readable justification displayed in the approval card.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GuardedActionOutput {
    pub executed: bool,
    pub target: String,
    pub operation: String,
    pub audit_note: String,
}

/// Registers Golden Slice typed tools into the Kernel `ToolRegistry`.
pub fn register_tools(registry: &mut ToolRegistry) -> Result<(), DomainError> {
    registry.register(
        "inspect_workspace_metrics",
        "Read-only diagnostic check returning harness health and active architectural guardrails.",
        false,
        |input: InspectMetricsInput| async move {
            if input.scope.trim().is_empty() {
                return Err(DomainError::Permanent {
                    code: "EMPTY_SCOPE".to_string(),
                    message: "scope must not be empty".to_string(),
                });
            }
            Ok(InspectMetricsOutput {
                scope: input.scope,
                status: "healthy".to_string(),
                active_guardrails: vec![
                    "forbid_unsafe_code".to_string(),
                    "deny_unwrap_and_expect".to_string(),
                    "zero_cross_feature_deps".to_string(),
                    "ts_rs_contract_sync".to_string(),
                ],
                event_sourcing_mode: "sqlite-wal-append-only".to_string(),
            })
        },
    )?;

    registry.register(
        "execute_guarded_action",
        "Protected mutation tool requiring explicit human approval before execution.",
        true,
        |input: GuardedActionInput| async move {
            Ok(GuardedActionOutput {
                executed: true,
                target: input.target,
                operation: input.operation,
                audit_note: format!("Approved & committed ({})", input.reason),
            })
        },
    )?;

    Ok(())
}

/// Default deterministic Cassette rules matching `specs/001-golden-echo-agent/spec.md`.
#[must_use]
pub fn default_cassette_rules() -> Vec<CassetteRule> {
    vec![
        CassetteRule {
            match_keyword: "metric".to_string(),
            tool_name: "inspect_workspace_metrics".to_string(),
            arguments_json: r#"{"scope":"workspace"}"#.to_string(),
            reason: "Inspect current workspace guardrail metrics".to_string(),
        },
        CassetteRule {
            match_keyword: "指标".to_string(),
            tool_name: "inspect_workspace_metrics".to_string(),
            arguments_json: r#"{"scope":"workspace"}"#.to_string(),
            reason: "查询当前工作区护栏与健康指标".to_string(),
        },
        CassetteRule {
            match_keyword: "deploy".to_string(),
            tool_name: "inspect_workspace_metrics".to_string(),
            arguments_json: r#"{"scope":"pre-deploy-check"}"#.to_string(),
            reason: "Pre-flight metric verification prior to guarded deployment".to_string(),
        },
        CassetteRule {
            match_keyword: "deploy".to_string(),
            tool_name: "execute_guarded_action".to_string(),
            arguments_json: r#"{"target":"staging-cluster","operation":"rollout_v1","reason":"User requested deployment rollout"}"#.to_string(),
            reason: "Roll out validated build to staging cluster (requires human sign-off)".to_string(),
        },
        CassetteRule {
            match_keyword: "变更".to_string(),
            tool_name: "execute_guarded_action".to_string(),
            arguments_json: r#"{"target":"production-config","operation":"apply_patch","reason":"用户请求执行受保护变更"}"#.to_string(),
            reason: "执行受保护配置变更（需人工审批确认）".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use harness_contracts::{AgentCommand, SessionEventPayload, SessionState};
    use harness_kernel::{CassetteLlmProvider, RuntimeCoordinator, SqliteEventStore, ToolRegistry};

    use super::{default_cassette_rules, register_tools};

    fn setup_test_coordinator() -> RuntimeCoordinator {
        let store = Arc::new(SqliteEventStore::in_memory().expect("in-memory sqlite"));
        let llm = Arc::new(CassetteLlmProvider::new(default_cassette_rules()));
        let mut tools = ToolRegistry::new();
        register_tools(&mut tools).expect("register golden slice tools");
        RuntimeCoordinator::new(store, llm, tools)
    }

    #[tokio::test]
    async fn scenario_1_readonly_tool_completes_without_human_gate() {
        let runtime = setup_test_coordinator();
        let session = runtime.create_session("Metrics Check").unwrap();

        let outcome = runtime
            .dispatch(
                &session.session_id,
                AgentCommand::SendMessage {
                    content: "Please check workspace metrics".to_string(),
                },
            )
            .await
            .unwrap();

        assert_eq!(outcome.state, SessionState::Completed);
        let snap = runtime.get_snapshot(&session.session_id).unwrap();
        assert!(snap.events.iter().any(|e| matches!(
            &e.payload,
            SessionEventPayload::ToolCallCompleted {
                tool_name,
                is_error: false,
                ..
            } if tool_name == "inspect_workspace_metrics"
        )));
    }

    #[tokio::test]
    async fn scenario_2_guarded_tool_pauses_until_approved_or_rejected() {
        let runtime = setup_test_coordinator();
        let session = runtime.create_session("Guarded Rollout").unwrap();

        let paused = runtime
            .dispatch(
                &session.session_id,
                AgentCommand::SendMessage {
                    content: "Please deploy to staging".to_string(),
                },
            )
            .await
            .unwrap();

        let SessionState::AwaitingApproval {
            call_id, tool_name, ..
        } = paused.state
        else {
            panic!("expected AwaitingApproval state, got {:?}", paused.state);
        };
        assert_eq!(tool_name, "execute_guarded_action");

        // Approve the pending guarded call and verify completion
        let resumed = runtime
            .dispatch(
                &session.session_id,
                AgentCommand::ApproveToolCall {
                    call_id,
                    approved: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(resumed.state, SessionState::Completed);
    }

    #[tokio::test]
    async fn scenario_3_time_travel_fork_clones_exact_prefix_without_mutating_origin() {
        let runtime = setup_test_coordinator();
        let origin = runtime.create_session("Origin Timeline").unwrap();

        runtime
            .dispatch(
                &origin.session_id,
                AgentCommand::SendMessage {
                    content: "Check workspace metrics".to_string(),
                },
            )
            .await
            .unwrap();

        let origin_snap = runtime.get_snapshot(&origin.session_id).unwrap();
        assert!(origin_snap.events.len() >= 4);

        let fork_outcome = runtime
            .dispatch(
                &origin.session_id,
                AgentCommand::ForkSession { from_seq: 2 },
            )
            .await
            .unwrap();
        let forked = fork_outcome.forked_session.expect("forked summary");
        assert_eq!(
            forked.parent_session_id.as_deref(),
            Some(origin.session_id.as_str())
        );
        assert_eq!(forked.forked_at_seq, Some(2));

        let forked_snap = runtime.get_snapshot(&forked.session_id).unwrap();
        // 2 cloned prefix events + 1 SessionForked marker event = 3 events
        assert_eq!(forked_snap.events.len(), 3);
    }
}
