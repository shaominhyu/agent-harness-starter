import { useCallback, useEffect, useState } from "react";
import type {
  HealthResponse,
  SessionEvent,
  SessionState,
  SessionSummary,
  ToolDefinitionDto,
} from "../../../shared/types";
import {
  createSession,
  fetchHealth,
  fetchSessionSnapshot,
  fetchSessions,
  fetchTools,
  sendSessionCommand,
  subscribeSessionEvents,
} from "./api";
import { EventTimeline } from "./EventTimeline";

export function App() {
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [tools, setTools] = useState<ToolDefinitionDto[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [events, setEvents] = useState<SessionEvent[]>([]);
  const [sessionState, setSessionState] = useState<SessionState>({ kind: "idle" });
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  const refreshSessions = useCallback(async () => {
    const list = await fetchSessions();
    setSessions(list);
    return list;
  }, []);

  useEffect(() => {
    void (async () => {
      try {
        const [h, t, list] = await Promise.all([fetchHealth(), fetchTools(), refreshSessions()]);
        setHealth(h);
        setTools(t);
        const first = list[0];
        if (first) {
          setActiveId(first.session_id);
        } else {
          const created = await createSession({ title: "Golden Slice Session #1" });
          setSessions([created]);
          setActiveId(created.session_id);
        }
      } catch (err) {
        setErrorBanner(err instanceof Error ? err.message : String(err));
      }
    })();
  }, [refreshSessions]);

  useEffect(() => {
    if (!activeId) return;
    let unsubscribe: (() => void) | null = null;

    void (async () => {
      try {
        const snap = await fetchSessionSnapshot(activeId);
        setEvents(snap.events);
        setSessionState(snap.summary.state);
        const lastSeq = snap.summary.last_seq;

        unsubscribe = subscribeSessionEvents(activeId, lastSeq, (liveEv) => {
          setEvents((prev) =>
            prev.some((existing) => existing.seq === liveEv.seq) ? prev : [...prev, liveEv]
          );
          if (liveEv.payload.type === "state_changed") {
            setSessionState(liveEv.payload.state);
          }
        });
      } catch (err) {
        setErrorBanner(err instanceof Error ? err.message : String(err));
      }
    })();

    return () => {
      unsubscribe?.();
    };
  }, [activeId]);

  async function handleNewSession() {
    setBusy(true);
    setErrorBanner(null);
    try {
      const created = await createSession({
        title: `Agent Session #${sessions.length + 1}`,
      });
      await refreshSessions();
      setActiveId(created.session_id);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function submitMessage(text: string) {
    if (!activeId || !text.trim()) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      setInput("");
      const outcome = await sendSessionCommand(activeId, {
        kind: "send_message",
        content: text.trim(),
      });
      setSessionState(outcome.state);
      await refreshSessions();
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleApproval(callId: string, approved: boolean) {
    if (!activeId) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      const outcome = await sendSessionCommand(activeId, {
        kind: "approve_tool_call",
        call_id: callId,
        approved,
      });
      setSessionState(outcome.state);
      await refreshSessions();
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleFork(fromSeq: number) {
    if (!activeId) return;
    setBusy(true);
    setErrorBanner(null);
    try {
      const outcome = await sendSessionCommand(activeId, {
        kind: "fork_session",
        from_seq: fromSeq,
      });
      await refreshSessions();
      if (outcome.forked_session) {
        setActiveId(outcome.forked_session.session_id);
      }
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="cockpit-layout">
      <aside className="sidebar">
        <div>
          <h1 className="brand-title">Agent Harness Cockpit</h1>
          <p className="brand-sub">
            Provider: <code>{health?.llm_provider ?? "connecting..."}</code>
          </p>
        </div>

        <button type="button" className="btn" disabled={busy} onClick={() => void handleNewSession()}>
          + New Event-Sourced Session
        </button>

        <div className="session-list">
          {sessions.map((s) => (
            <button
              key={s.session_id}
              type="button"
              className={`session-item ${s.session_id === activeId ? "active" : ""}`}
              onClick={() => setActiveId(s.session_id)}
            >
              <div style={{ fontWeight: 600, fontSize: 13 }}>{s.title}</div>
              <div className="brand-sub">
                state: <code>{s.state.kind}</code> · events: {s.last_seq}
              </div>
            </button>
          ))}
        </div>

        <div style={{ borderTop: "1px solid var(--border)", paddingTop: 10 }}>
          <div className="brand-sub" style={{ marginBottom: 6 }}>
            Registered Schemars Tools ({tools.length})
          </div>
          {tools.map((t) => (
            <div key={t.name} className="brand-sub" style={{ marginBottom: 4 }}>
              • <code>{t.name}</code> {t.requires_approval ? "(guarded)" : "(read-only)"}
            </div>
          ))}
        </div>
      </aside>

      <main className="main-pane">
        <header className="topbar">
          <div>
            <strong>Session:</strong> <code>{activeId ?? "none"}</code>
          </div>
          <span className={`badge ${badgeTone(sessionState)}`}>
            STATE: {sessionState.kind.toUpperCase()}
          </span>
        </header>

        {errorBanner ? (
          <div className="event-card" style={{ margin: "12px 20px 0", borderColor: "var(--danger)" }}>
            <strong>Error:</strong> {errorBanner}
          </div>
        ) : null}

        <EventTimeline
          events={events}
          currentState={sessionState}
          busy={busy}
          onApprove={(callId, ok) => void handleApproval(callId, ok)}
          onForkAtSeq={(seq) => void handleFork(seq)}
        />

        <footer className="composer">
          <div className="quick-chips">
            <button
              type="button"
              className="btn secondary"
              disabled={busy || sessionState.kind === "awaiting_approval"}
              onClick={() => void submitMessage("Check workspace metrics")}
            >
              Quick Verify 1: Read-Only Tool (`metrics`)
            </button>
            <button
              type="button"
              className="btn secondary"
              disabled={busy || sessionState.kind === "awaiting_approval"}
              onClick={() => void submitMessage("Please deploy rollout to staging")}
            >
              Quick Verify 2: Guarded Tool + Approval Gate (`deploy`)
            </button>
          </div>

          <form
            className="input-row"
            onSubmit={(e) => {
              e.preventDefault();
              void submitMessage(input);
            }}
          >
            <input
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder="Send natural language command to Rust Session Actor..."
              disabled={busy || sessionState.kind === "awaiting_approval"}
            />
            <button
              type="submit"
              className="btn"
              disabled={busy || !input.trim() || sessionState.kind === "awaiting_approval"}
            >
              Dispatch
            </button>
          </form>
        </footer>
      </main>
    </div>
  );
}

function badgeTone(state: SessionState): string {
  switch (state.kind) {
    case "completed":
      return "ok";
    case "awaiting_approval":
    case "thinking":
    case "executing_tool":
      return "warn";
    case "failed":
      return "danger";
    case "idle":
      return "";
  }
}
