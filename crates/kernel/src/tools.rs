use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use harness_contracts::{DomainError, ToolDefinitionDto};
use schemars::{JsonSchema, schema_for};
use serde::{Serialize, de::DeserializeOwned};

type BoxToolFuture = Pin<Box<dyn Future<Output = Result<String, DomainError>> + Send>>;
type ErasedHandler = Arc<dyn Fn(String) -> BoxToolFuture + Send + Sync>;

#[derive(Clone)]
struct RegisteredTool {
    definition: ToolDefinitionDto,
    schema_value: serde_json::Value,
    handler: ErasedHandler,
}

/// Compile-time type-safe Tool Registry.
///
/// Derives JSON Schema directly from the Rust input struct `I: JsonSchema`,
/// guaranteeing zero drift between LLM tool schemas and actual Rust execution handlers.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, RegisteredTool>,
}

impl ToolRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<I, O, F, Fut>(
        &mut self,
        name: &str,
        description: &str,
        requires_approval: bool,
        handler: F,
    ) -> Result<(), DomainError>
    where
        I: DeserializeOwned + JsonSchema + Send + 'static,
        O: Serialize + Send + 'static,
        F: Fn(I) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<O, DomainError>> + Send + 'static,
    {
        let root_schema = schema_for!(I);
        let schema_value =
            serde_json::to_value(&root_schema).map_err(|err| DomainError::Permanent {
                code: "SCHEMA_SERIALIZE_ERROR".to_string(),
                message: err.to_string(),
            })?;
        let parameters_schema_json =
            serde_json::to_string_pretty(&schema_value).map_err(|err| DomainError::Permanent {
                code: "SCHEMA_STRINGIFY_ERROR".to_string(),
                message: err.to_string(),
            })?;

        let handler = Arc::new(handler);
        let tool_name_owned = name.to_string();
        let erased: ErasedHandler = Arc::new(move |raw_json: String| {
            let handler = Arc::clone(&handler);
            let t_name = tool_name_owned.clone();
            Box::pin(async move {
                let parsed: I =
                    serde_json::from_str(&raw_json).map_err(|err| DomainError::Permanent {
                        code: "INVALID_TOOL_ARGUMENTS".to_string(),
                        message: format!("tool '{t_name}' input failed schema parse: {err}"),
                    })?;
                let out = handler(parsed).await?;
                serde_json::to_string(&out).map_err(|err| DomainError::Permanent {
                    code: "TOOL_OUTPUT_SERIALIZE_ERROR".to_string(),
                    message: err.to_string(),
                })
            })
        });

        self.tools.insert(
            name.to_string(),
            RegisteredTool {
                definition: ToolDefinitionDto {
                    name: name.to_string(),
                    description: description.to_string(),
                    requires_approval,
                    parameters_schema_json,
                },
                schema_value,
                handler: erased,
            },
        );
        Ok(())
    }

    #[must_use]
    pub fn definitions(&self) -> Vec<ToolDefinitionDto> {
        self.tools.values().map(|t| t.definition.clone()).collect()
    }

    #[must_use]
    pub fn tool_names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    #[must_use]
    pub fn requires_approval(&self, tool_name: &str) -> Option<bool> {
        self.tools
            .get(tool_name)
            .map(|t| t.definition.requires_approval)
    }

    #[must_use]
    pub fn export_json_catalog(&self) -> serde_json::Value {
        let items: Vec<serde_json::Value> = self
            .tools
            .values()
            .map(|t| {
                serde_json::json!({
                    "name": t.definition.name,
                    "description": t.definition.description,
                    "requires_approval": t.definition.requires_approval,
                    "parameters": t.schema_value,
                })
            })
            .collect();
        serde_json::json!({
            "version": 1,
            "generator": "harness-server::export_contracts",
            "tools": items,
        })
    }

    pub async fn execute(
        &self,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<String, DomainError> {
        let tool = self
            .tools
            .get(tool_name)
            .ok_or_else(|| DomainError::NotFound {
                resource: "tool".to_string(),
                id: tool_name.to_string(),
            })?;
        (tool.handler)(arguments_json.to_string()).await
    }
}
