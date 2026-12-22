use async_trait::async_trait;
use harness_contracts::{DomainError, SessionEvent, SessionEventPayload, ToolDefinitionDto};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ports::{LlmDecision, LlmProvider, LlmToolCall};

/// Declarative rule for `CassetteLlmProvider` enabling zero-token, millisecond deterministic replay tests.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CassetteRule {
    pub match_keyword: String,
    pub tool_name: String,
    pub arguments_json: String,
    pub reason: String,
}

/// Deterministic Replay & Offline Golden-Slice LLM Provider (inspired by `rig-cassette`).
///
/// Reconstructs the current turn context purely from immutable `SessionEvent` history,
/// ensuring 100% deterministic CI/local verification with zero external API keys.
#[derive(Debug, Clone, Default)]
pub struct CassetteLlmProvider {
    rules: Vec<CassetteRule>,
}

impl CassetteLlmProvider {
    #[must_use]
    pub fn new(rules: Vec<CassetteRule>) -> Self {
        Self { rules }
    }
}

#[async_trait]
impl LlmProvider for CassetteLlmProvider {
    fn provider_name(&self) -> &'static str {
        "cassette-deterministic-replay"
    }

    async fn decide(
        &self,
        events: &[SessionEvent],
        tools: &[ToolDefinitionDto],
    ) -> Result<LlmDecision, DomainError> {
        // Find the latest user message index to isolate the active turn's tool history
        let mut last_user_idx = 0usize;
        let mut latest_user_text = String::new();
        for (idx, ev) in events.iter().enumerate() {
            if let SessionEventPayload::UserMessageSubmitted { content } = &ev.payload {
                last_user_idx = idx;
                latest_user_text.clone_from(content);
            }
        }

        let turn_events = events.get(last_user_idx..).unwrap_or_default();
        let mut completed_tools: Vec<(String, String, bool)> = Vec::new();
        let mut rejected_tools: Vec<String> = Vec::new();

        for ev in turn_events {
            match &ev.payload {
                SessionEventPayload::ToolCallCompleted {
                    tool_name,
                    output_json,
                    is_error,
                    ..
                } => {
                    completed_tools.push((tool_name.clone(), output_json.clone(), *is_error));
                }
                SessionEventPayload::ToolApprovalResolved {
                    call_id,
                    approved: false,
                } => {
                    rejected_tools.push(call_id.clone());
                }
                _ => {}
            }
        }

        if !rejected_tools.is_empty() {
            return Ok(LlmDecision::Respond {
                content: format!(
                    "Understood — human approval was declined for call `{}`. No guarded state mutation was executed.",
                    rejected_tools.join(", ")
                ),
            });
        }

        let lower = latest_user_text.to_lowercase();
        let available: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();

        // Check custom declarative rules first
        for rule in &self.rules {
            let already_ran = completed_tools.iter().any(|(n, _, _)| n == &rule.tool_name);
            if lower.contains(&rule.match_keyword.to_lowercase())
                && available.contains(&rule.tool_name.as_str())
                && !already_ran
            {
                return Ok(LlmDecision::InvokeTool(LlmToolCall {
                    call_id: format!("call_{}", Uuid::new_v4().simple()),
                    tool_name: rule.tool_name.clone(),
                    arguments_json: rule.arguments_json.clone(),
                    reason: rule.reason.clone(),
                }));
            }
        }

        // Synthesize final grounded summary from completed tool outputs
        if completed_tools.is_empty() {
            Ok(LlmDecision::Respond {
                content: format!(
                    "[Cassette Replay] Processed request: \"{latest_user_text}\". Try asking about `metrics` or triggering a `deploy` / `变更` action to test the approval gate."
                ),
            })
        } else {
            let summary: Vec<String> = completed_tools
                .iter()
                .map(|(name, out, is_err)| {
                    if *is_err {
                        format!("- `{name}` reported error: {out}")
                    } else {
                        format!("- `{name}` output: `{out}`")
                    }
                })
                .collect();
            Ok(LlmDecision::Respond {
                content: format!(
                    "Completed deterministic tool workflow for \"{latest_user_text}\":\n{}",
                    summary.join("\n")
                ),
            })
        }
    }
}

/// Configuration for OpenAI-compatible inference gateways (OpenAI, DeepSeek, TensorZero, vLLM).
#[derive(Debug, Clone)]
pub struct OpenAiCompatConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

pub struct OpenAiCompatProvider {
    cfg: OpenAiCompatConfig,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    #[must_use]
    pub fn new(cfg: OpenAiCompatConfig) -> Self {
        Self {
            cfg,
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    fn provider_name(&self) -> &'static str {
        "openai-compatible-http"
    }

    async fn decide(
        &self,
        events: &[SessionEvent],
        tools: &[ToolDefinitionDto],
    ) -> Result<LlmDecision, DomainError> {
        let mut messages = vec![serde_json::json!({
            "role": "system",
            "content": "You are a deterministic full-stack agent running inside a Rust event-sourced harness."
        })];

        for ev in events {
            match &ev.payload {
                SessionEventPayload::UserMessageSubmitted { content } => {
                    messages.push(serde_json::json!({ "role": "user", "content": content }));
                }
                SessionEventPayload::AssistantMessageCompleted { content } => {
                    messages.push(serde_json::json!({ "role": "assistant", "content": content }));
                }
                SessionEventPayload::ToolCallCompleted {
                    tool_name,
                    output_json,
                    ..
                } => {
                    messages.push(serde_json::json!({
                        "role": "user",
                        "content": format!("[Tool Result `{tool_name}`]: {output_json}")
                    }));
                }
                _ => {}
            }
        }

        let tool_specs: Vec<serde_json::Value> = tools
            .iter()
            .filter_map(|t| {
                let schema: serde_json::Value =
                    serde_json::from_str(&t.parameters_schema_json).ok()?;
                Some(serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": schema,
                    }
                }))
            })
            .collect();

        let url = format!(
            "{}/chat/completions",
            self.cfg.base_url.trim_end_matches('/')
        );
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&self.cfg.api_key)
            .json(&serde_json::json!({
                "model": self.cfg.model,
                "messages": messages,
                "tools": tool_specs,
            }))
            .send()
            .await
            .map_err(|err| DomainError::Transient {
                retry_after_ms: 1_000,
                message: format!("LLM HTTP transport failure: {err}"),
            })?;

        let status = resp.status();
        if status.as_u16() == 429 || status.is_server_error() {
            return Err(DomainError::Transient {
                retry_after_ms: 2_000,
                message: format!("upstream LLM returned retryable status {status}"),
            });
        }
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(DomainError::Permanent {
                code: format!("LLM_HTTP_{}", status.as_u16()),
                message: body,
            });
        }

        let json: serde_json::Value = resp.json().await.map_err(|err| DomainError::Permanent {
            code: "LLM_INVALID_JSON".to_string(),
            message: err.to_string(),
        })?;

        let choice_msg = &json["choices"][0]["message"];
        if let Some(tc) = choice_msg["tool_calls"].as_array().and_then(|a| a.first()) {
            let call_id = tc["id"].as_str().map_or_else(
                || format!("call_{}", Uuid::new_v4().simple()),
                str::to_string,
            );
            let tool_name = tc["function"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let arguments_json = tc["function"]["arguments"]
                .as_str()
                .unwrap_or("{}")
                .to_string();
            return Ok(LlmDecision::InvokeTool(LlmToolCall {
                call_id,
                tool_name,
                arguments_json,
                reason: "Requested by upstream LLM provider".to_string(),
            }));
        }

        let content = choice_msg["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        Ok(LlmDecision::Respond { content })
    }
}
