import type { SessionEvent, SessionState } from "../../../shared/types";

interface EventTimelineProps {
  events: SessionEvent[];
  currentState: SessionState;
  busy: boolean;
  onApprove: (callId: string, approved: boolean) => void;
  onForkAtSeq: (seq: number) => void;
}

export function EventTimeline({
  events,
  currentState,
  busy,
  onApprove,
  onForkAtSeq,
}: EventTimelineProps) {
  return (
    <div className="timeline">
      {events.length === 0 ? (
        <div className="event-card">
          <strong>Append-Only Event Log is empty.</strong>
          <p className="brand-sub">
            Send a message or click a Golden Slice quick-verify chip below to stream immutable{" "}
            <code>SessionEvent</code> frames from the Rust Actor.
          </p>
        </div>
      ) : null}

      {events.map((ev) => (
        <div key={ev.seq} className="event-card">
          <div className="event-header">
            <span>
              <strong>#{ev.seq}</strong> · <code>{ev.payload.type}</code>
            </span>
            <button
              type="button"
              className="btn secondary"
              disabled={busy}
              onClick={() => onForkAtSeq(ev.seq)}
              title="Clone immutable event history 1..=seq into an isolated branch session"
            >
              Fork @{ev.seq}
            </button>
          </div>
          {renderPayload(ev)}
        </div>
      ))}

      {currentState.kind === "awaiting_approval" ? (
        <div className="event-card approval">
          <div className="event-header">
            <span className="badge warn">HUMAN APPROVAL GATE</span>
            <code>call_id: {currentState.call_id}</code>
          </div>
          <p style={{ margin: "4px 0 8px" }}>
            Agent requested guarded tool <strong>{currentState.tool_name}</strong>:{" "}
            {currentState.reason}
          </p>
          <pre className="code-block">{currentState.arguments_json}</pre>
          <div className="btn-row" style={{ marginTop: 10 }}>
            <button
              type="button"
              className="btn ok"
              disabled={busy}
              onClick={() => onApprove(currentState.call_id, true)}
            >
              Approve &amp; Execute
            </button>
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => onApprove(currentState.call_id, false)}
            >
              Reject Mutation
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function renderPayload(ev: SessionEvent) {
  const p = ev.payload;
  switch (p.type) {
    case "user_message_submitted":
      return <div><strong>User:</strong> {p.content}</div>;
    case "assistant_message_completed":
      return <div style={{ whiteSpace: "pre-wrap" }}><strong>Agent:</strong> {p.content}</div>;
    case "tool_call_requested":
      return (
        <div>
          <div>
            Tool Request: <code>{p.tool_name}</code>{" "}
            {p.requires_approval ? <span className="badge warn">guarded</span> : <span className="badge ok">read-only</span>}
          </div>
          <pre className="code-block">{p.arguments_json}</pre>
        </div>
      );
    case "tool_approval_resolved":
      return (
        <div>
          Human Decision for <code>{p.call_id}</code>:{" "}
          <strong>{p.approved ? "APPROVED" : "REJECTED"}</strong>
        </div>
      );
    case "tool_call_completed":
      return (
        <div>
          <div>
            Tool Output (<code>{p.tool_name}</code>){p.is_error ? " [ERROR]" : ""}:
          </div>
          <pre className="code-block">{p.output_json}</pre>
        </div>
      );
    case "state_changed":
      return (
        <div className="brand-sub">
          State transition → <code>{p.state.kind}</code>
        </div>
      );
    case "session_forked":
      return (
        <div className="brand-sub">
          Forked from parent <code>{p.parent_session_id}</code> at event <strong>#{p.forked_at_seq}</strong>
        </div>
      );
  }
}
