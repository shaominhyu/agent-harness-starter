//! Tier 4 Headless Agent Server Library (`Axum` HTTP + Resumable SSE Event Stream).

use std::convert::Infallible;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_core::Stream;
use harness_contracts::{
    AgentCommand, ApiErrorBody, CommandOutcome, CreateSessionRequest, DomainError, HealthResponse,
    SessionEvent, SessionSnapshot, SessionSummary, ToolDefinitionDto,
};
use harness_kernel::RuntimeCoordinator;
use serde::Deserialize;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::CorsLayer;

#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    #[serde(default)]
    pub after_seq: i64,
}

pub struct AppError(pub DomainError);

impl From<DomainError> for AppError {
    fn from(value: DomainError) -> Self {
        Self(value)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            DomainError::NotFound { .. } => StatusCode::NOT_FOUND,
            DomainError::Conflict { .. } => StatusCode::CONFLICT,
            DomainError::Transient { .. } => StatusCode::SERVICE_UNAVAILABLE,
            DomainError::Permanent { .. } => StatusCode::BAD_REQUEST,
        };
        (status, Json(ApiErrorBody { error: self.0 })).into_response()
    }
}

pub fn build_router(runtime: RuntimeCoordinator) -> Router {
    Router::new()
        .route("/api/health", get(get_health))
        .route("/api/tools", get(list_tools))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/{id}", get(get_session_snapshot))
        .route("/api/sessions/{id}/commands", post(post_command))
        .route("/api/sessions/{id}/events", get(stream_session_events))
        .layer(CorsLayer::permissive())
        .with_state(runtime)
}

async fn get_health(State(runtime): State<RuntimeCoordinator>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        llm_provider: runtime.provider_name().to_string(),
        registered_tools: runtime.tools().tool_names(),
    })
}

async fn list_tools(State(runtime): State<RuntimeCoordinator>) -> Json<Vec<ToolDefinitionDto>> {
    Json(runtime.tools().definitions())
}

async fn list_sessions(
    State(runtime): State<RuntimeCoordinator>,
) -> Result<Json<Vec<SessionSummary>>, AppError> {
    Ok(Json(runtime.list_sessions()?))
}

async fn create_session(
    State(runtime): State<RuntimeCoordinator>,
    Json(req): Json<CreateSessionRequest>,
) -> Result<(StatusCode, Json<SessionSummary>), AppError> {
    let title = if req.title.trim().is_empty() {
        "Untitled Agent Session"
    } else {
        req.title.trim()
    };
    let summary = runtime.create_session(title)?;
    Ok((StatusCode::CREATED, Json(summary)))
}

async fn get_session_snapshot(
    State(runtime): State<RuntimeCoordinator>,
    Path(session_id): Path<String>,
) -> Result<Json<SessionSnapshot>, AppError> {
    Ok(Json(runtime.get_snapshot(&session_id)?))
}

async fn post_command(
    State(runtime): State<RuntimeCoordinator>,
    Path(session_id): Path<String>,
    Json(cmd): Json<AgentCommand>,
) -> Result<Json<CommandOutcome>, AppError> {
    let outcome = runtime.dispatch(&session_id, cmd).await?;
    Ok(Json(outcome))
}

async fn stream_session_events(
    State(runtime): State<RuntimeCoordinator>,
    Path(session_id): Path<String>,
    Query(query): Query<EventsQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    // Subscribe BEFORE reading historical backlog so zero live frames slip through the gap
    let live_rx = runtime.subscribe_events();
    let backlog = runtime.load_events_after(&session_id, query.after_seq)?;
    let max_replayed_seq = backlog.last().map_or(query.after_seq, |e| e.seq);

    let stream = async_stream_events(session_id, backlog, max_replayed_seq, live_rx);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

fn async_stream_events(
    session_id: String,
    backlog: Vec<SessionEvent>,
    max_replayed_seq: i64,
    live_rx: tokio::sync::broadcast::Receiver<SessionEvent>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(128);
    tokio::spawn(async move {
        for ev in backlog {
            if let Some(sse_ev) = format_sse_event(&ev)
                && tx.send(Ok(sse_ev)).await.is_err()
            {
                return;
            }
        }

        let mut bstream = BroadcastStream::new(live_rx);
        while let Some(item) = tokio_stream::StreamExt::next(&mut bstream).await {
            if let Ok(ev) = item
                && ev.session_id == session_id
                && ev.seq > max_replayed_seq
                && let Some(sse_ev) = format_sse_event(&ev)
                && tx.send(Ok(sse_ev)).await.is_err()
            {
                return;
            }
        }
    });
    tokio_stream::wrappers::ReceiverStream::new(rx)
}

fn format_sse_event(ev: &SessionEvent) -> Option<Event> {
    let json = serde_json::to_string(ev).ok()?;
    Some(
        Event::default()
            .id(ev.seq.to_string())
            .event("session_event")
            .data(json),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use harness_contracts::{CommandOutcome, HealthResponse, SessionSummary};
    use harness_kernel::{CassetteLlmProvider, RuntimeCoordinator, SqliteEventStore, ToolRegistry};
    use tower::ServiceExt;

    use super::build_router;

    fn test_app() -> axum::Router {
        let store = Arc::new(SqliteEventStore::in_memory().unwrap());
        let llm = Arc::new(CassetteLlmProvider::new(
            feature_echo_agent::default_cassette_rules(),
        ));
        let mut tools = ToolRegistry::new();
        feature_echo_agent::register_tools(&mut tools).unwrap();
        build_router(RuntimeCoordinator::new(store, llm, tools))
    }

    #[tokio::test]
    async fn health_and_session_command_http_roundtrip() {
        let app = test_app();

        let health_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health_res.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(health_res.into_body(), 64 * 1024)
            .await
            .unwrap();
        let health: HealthResponse = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(health.registered_tools.len(), 2);

        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/sessions")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"title":"HTTP E2E"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let created_bytes = axum::body::to_bytes(create_res.into_body(), 64 * 1024)
            .await
            .unwrap();
        let session: SessionSummary = serde_json::from_slice(&created_bytes).unwrap();

        let cmd_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/sessions/{}/commands", session.session_id))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"kind":"send_message","content":"Check workspace metrics"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cmd_res.status(), StatusCode::OK);
        let outcome_bytes = axum::body::to_bytes(cmd_res.into_body(), 64 * 1024)
            .await
            .unwrap();
        let outcome: CommandOutcome = serde_json::from_slice(&outcome_bytes).unwrap();
        assert!(outcome.accepted);
    }
}
