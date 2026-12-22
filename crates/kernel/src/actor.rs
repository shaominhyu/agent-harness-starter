use std::{collections::HashMap, sync::Arc};

use harness_contracts::{
    AgentCommand, CommandOutcome, DomainError, SessionEvent, SessionEventPayload, SessionSnapshot,
    SessionState, SessionSummary, fold_session_state,
};
use tokio::sync::{RwLock, broadcast, mpsc, oneshot};

use crate::{
    ports::{EventStore, LlmDecision, LlmProvider},
    tools::ToolRegistry,
};

const MAX_TOOL_STEPS_PER_TURN: usize = 6;
const ACTOR_MAILBOX_CAPACITY: usize = 32;
const EVENT_BROADCAST_CAPACITY: usize = 128;

struct ActorEnvelope {
    cmd: AgentCommand,
    reply: oneshot::Sender<Result<SessionState, DomainError>>,
}

/// Coordinates lightweight per-session `Tokio` Actors communicating strictly over bounded channels.
#[derive(Clone)]
pub struct RuntimeCoordinator {
    store: Arc<dyn EventStore>,
    llm: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    mailboxes: Arc<RwLock<HashMap<String, mpsc::Sender<ActorEnvelope>>>>,
    broadcaster: broadcast::Sender<SessionEvent>,
}

impl RuntimeCoordinator {
    #[must_use]
    pub fn new(store: Arc<dyn EventStore>, llm: Arc<dyn LlmProvider>, tools: ToolRegistry) -> Self {
        let (broadcaster, _) = broadcast::channel(EVENT_BROADCAST_CAPACITY);
        Self {
            store,
            llm,
            tools: Arc::new(tools),
            mailboxes: Arc::new(RwLock::new(HashMap::new())),
            broadcaster,
        }
    }

    #[must_use]
    pub fn provider_name(&self) -> &'static str {
        self.llm.provider_name()
    }

    #[must_use]
    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    #[must_use]
    pub fn subscribe_events(&self) -> broadcast::Receiver<SessionEvent> {
        self.broadcaster.subscribe()
    }

    pub fn create_session(&self, title: &str) -> Result<SessionSummary, DomainError> {
        self.store.create_session(title, None)
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionSummary>, DomainError> {
        self.store.list_sessions()
    }

    pub fn get_snapshot(&self, session_id: &str) -> Result<SessionSnapshot, DomainError> {
        let summary = self.store.get_session(session_id)?;
        let events = self.store.load_events(session_id, 0)?;
        Ok(SessionSnapshot { summary, events })
    }

    pub fn load_events_after(
        &self,
        session_id: &str,
        after_seq: i64,
    ) -> Result<Vec<SessionEvent>, DomainError> {
        let _ = self.store.get_session(session_id)?;
        self.store.load_events(session_id, after_seq)
    }

    pub async fn dispatch(
        &self,
        session_id: &str,
        command: AgentCommand,
    ) -> Result<CommandOutcome, DomainError> {
        let _ = self.store.get_session(session_id)?;

        if let AgentCommand::ForkSession { from_seq } = command {
            let forked = self.store.fork_session(session_id, from_seq)?;
            let state = forked.state.clone();
            return Ok(CommandOutcome {
                accepted: true,
                session_id: session_id.to_string(),
                forked_session: Some(forked),
                state,
            });
        }

        let sender = self.ensure_actor(session_id).await;
        let (reply_tx, reply_rx) = oneshot::channel();
        sender
            .send(ActorEnvelope {
                cmd: command,
                reply: reply_tx,
            })
            .await
            .map_err(|_| DomainError::Transient {
                retry_after_ms: 200,
                message: "session actor mailbox closed; retry command".to_string(),
            })?;

        let state = reply_rx.await.map_err(|_| DomainError::Permanent {
            code: "ACTOR_DROPPED_REPLY".to_string(),
            message: "session actor terminated before replying".to_string(),
        })??;

        Ok(CommandOutcome {
            accepted: true,
            session_id: session_id.to_string(),
            forked_session: None,
            state,
        })
    }

    async fn ensure_actor(&self, session_id: &str) -> mpsc::Sender<ActorEnvelope> {
        {
            let guard = self.mailboxes.read().await;
            if let Some(existing) = guard.get(session_id)
                && !existing.is_closed()
            {
                return existing.clone();
            }
        }

        let mut guard = self.mailboxes.write().await;
        if let Some(existing) = guard.get(session_id)
            && !existing.is_closed()
        {
            return existing.clone();
        }

        let (tx, rx) = mpsc::channel(ACTOR_MAILBOX_CAPACITY);
        guard.insert(session_id.to_string(), tx.clone());

        let actor = SessionActor {
            session_id: session_id.to_string(),
            store: Arc::clone(&self.store),
            llm: Arc::clone(&self.llm),
            tools: Arc::clone(&self.tools),
            broadcaster: self.broadcaster.clone(),
        };
        tokio::spawn(actor.run(rx));
        tx
    }
}

struct SessionActor {
    session_id: String,
    store: Arc<dyn EventStore>,
    llm: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    broadcaster: broadcast::Sender<SessionEvent>,
}

impl SessionActor {
    async fn run(self, mut rx: mpsc::Receiver<ActorEnvelope>) {
        while let Some(envelope) = rx.recv().await {
            let result = self.handle_command(envelope.cmd).await;
            let _ = envelope.reply.send(result);
        }
    }

    fn emit(&self, payload: SessionEventPayload) -> Result<SessionEvent, DomainError> {
        let ev = self.store.append_event(&self.session_id, payload)?;
        let _ = self.broadcaster.send(ev.clone());
        Ok(ev)
    }

    fn emit_state(&self, state: SessionState) -> Result<SessionState, DomainError> {
        self.emit(SessionEventPayload::StateChanged {
            state: state.clone(),
        })?;
        Ok(state)
    }

    async fn handle_command(&self, cmd: AgentCommand) -> Result<SessionState, DomainError> {
        let history = self.store.load_events(&self.session_id, 0)?;
        let current_state = fold_session_state(&history);

        match cmd {
            AgentCommand::SendMessage { content } => {
                if matches!(current_state, SessionState::AwaitingApproval { .. }) {
                    return Err(DomainError::Conflict {
                        message: "session is awaiting tool approval; resolve approval before sending a new message".to_string(),
                    });
                }
                self.emit(SessionEventPayload::UserMessageSubmitted { content })?;
                self.drive_agent_loop().await
            }
            AgentCommand::ApproveToolCall { call_id, approved } => {
                let SessionState::AwaitingApproval {
                    call_id: pending_id,
                    tool_name,
                    arguments_json,
                    ..
                } = current_state
                else {
                    return Err(DomainError::Conflict {
                        message: "session is not currently awaiting tool approval".to_string(),
                    });
                };

                if pending_id != call_id {
                    return Err(DomainError::Conflict {
                        message: format!(
                            "approval call_id mismatch: expected '{pending_id}', got '{call_id}'"
                        ),
                    });
                }

                self.emit(SessionEventPayload::ToolApprovalResolved {
                    call_id: call_id.clone(),
                    approved,
                })?;

                if approved {
                    self.execute_tool_step(&call_id, &tool_name, &arguments_json)
                        .await?;
                }
                self.drive_agent_loop().await
            }
            AgentCommand::CancelRun => self.emit_state(SessionState::Idle),
            AgentCommand::ForkSession { .. } => Ok(current_state),
        }
    }

    async fn drive_agent_loop(&self) -> Result<SessionState, DomainError> {
        let tool_defs = self.tools.definitions();

        for _ in 0..MAX_TOOL_STEPS_PER_TURN {
            self.emit_state(SessionState::Thinking)?;
            let events = self.store.load_events(&self.session_id, 0)?;

            let decision = match self.llm.decide(&events, &tool_defs).await {
                Ok(d) => d,
                Err(err) => {
                    let recoverable = matches!(err, DomainError::Transient { .. });
                    let failed = SessionState::Failed {
                        recoverable,
                        message: err.to_string(),
                    };
                    self.emit_state(failed)?;
                    return Err(err);
                }
            };

            match decision {
                LlmDecision::Respond { content } => {
                    self.emit(SessionEventPayload::AssistantMessageCompleted { content })?;
                    return self.emit_state(SessionState::Completed);
                }
                LlmDecision::InvokeTool(call) => {
                    let requires_approval = self
                        .tools
                        .requires_approval(&call.tool_name)
                        .unwrap_or(false);
                    self.emit(SessionEventPayload::ToolCallRequested {
                        call_id: call.call_id.clone(),
                        tool_name: call.tool_name.clone(),
                        arguments_json: call.arguments_json.clone(),
                        requires_approval,
                        reason: call.reason.clone(),
                    })?;

                    if requires_approval {
                        return self.emit_state(SessionState::AwaitingApproval {
                            call_id: call.call_id,
                            tool_name: call.tool_name,
                            arguments_json: call.arguments_json,
                            reason: call.reason,
                        });
                    }

                    self.execute_tool_step(&call.call_id, &call.tool_name, &call.arguments_json)
                        .await?;
                }
            }
        }

        let budget_state = SessionState::Failed {
            recoverable: false,
            message: format!("exceeded max tool iteration budget ({MAX_TOOL_STEPS_PER_TURN})"),
        };
        self.emit_state(budget_state)
    }

    async fn execute_tool_step(
        &self,
        call_id: &str,
        tool_name: &str,
        arguments_json: &str,
    ) -> Result<(), DomainError> {
        self.emit_state(SessionState::ExecutingTool {
            call_id: call_id.to_string(),
            tool_name: tool_name.to_string(),
        })?;

        match self.tools.execute(tool_name, arguments_json).await {
            Ok(output_json) => {
                self.emit(SessionEventPayload::ToolCallCompleted {
                    call_id: call_id.to_string(),
                    tool_name: tool_name.to_string(),
                    output_json,
                    is_error: false,
                })?;
            }
            Err(err) => {
                let err_json = serde_json::json!({ "error": err.to_string() }).to_string();
                self.emit(SessionEventPayload::ToolCallCompleted {
                    call_id: call_id.to_string(),
                    tool_name: tool_name.to_string(),
                    output_json: err_json,
                    is_error: true,
                })?;
            }
        }
        Ok(())
    }
}
