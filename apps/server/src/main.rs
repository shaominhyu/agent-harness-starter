use std::{env, fs, net::SocketAddr, path::Path, sync::Arc};

use harness_contracts::DomainError;
use harness_kernel::{
    CassetteLlmProvider, LlmProvider, OpenAiCompatConfig, OpenAiCompatProvider, RuntimeCoordinator,
    SqliteEventStore, ToolRegistry,
};
use harness_server::build_router;
use tracing::info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,harness_server=debug,harness_kernel=debug".into()),
        )
        .init();

    let db_path = env::var("HARNESS_DB_PATH").unwrap_or_else(|_| "data/harness.db".to_string());
    if let Some(parent) = Path::new(&db_path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let store = Arc::new(SqliteEventStore::open(&db_path)?);
    let llm: Arc<dyn LlmProvider> = match env::var("LLM_API_KEY") {
        Ok(api_key) if !api_key.trim().is_empty() => {
            let base_url = env::var("LLM_BASE_URL")
                .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
            let model = env::var("LLM_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());
            info!("Using live OpenAI-compatible provider ({base_url}, model={model})");
            Arc::new(OpenAiCompatProvider::new(OpenAiCompatConfig {
                base_url,
                api_key,
                model,
            }))
        }
        _ => {
            info!("LLM_API_KEY not set — booting with deterministic CassetteLlmProvider");
            Arc::new(CassetteLlmProvider::new(
                feature_echo_agent::default_cassette_rules(),
            ))
        }
    };

    let mut tools = ToolRegistry::new();
    register_all_features(&mut tools)?;

    let coordinator = RuntimeCoordinator::new(store, llm, tools);
    let app = build_router(coordinator);

    let port: u16 = env::var("HARNESS_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8787);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!("Headless Agent Harness Server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn register_all_features(tools: &mut ToolRegistry) -> Result<(), DomainError> {
    feature_echo_agent::register_tools(tools)?;
    Ok(())
}
