import type {
  AgentCommand,
  CommandOutcome,
  CreateSessionRequest,
  HealthResponse,
  SessionEvent,
  SessionSnapshot,
  SessionSummary,
  ToolDefinitionDto,
} from "../../../shared/types";

async function requestJson<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    ...init,
    headers: {
      "content-type": "application/json",
      ...(init?.headers ?? {}),
    },
  });
  if (!res.ok) {
    const raw = await res.text();
    throw new Error(`HTTP ${res.status}: ${raw}`);
  }
  return (await res.json()) as T;
}

export function fetchHealth(): Promise<HealthResponse> {
  return requestJson<HealthResponse>("/api/health");
}

export function fetchTools(): Promise<ToolDefinitionDto[]> {
  return requestJson<ToolDefinitionDto[]>("/api/tools");
}

export function fetchSessions(): Promise<SessionSummary[]> {
  return requestJson<SessionSummary[]>("/api/sessions");
}

export function createSession(req: CreateSessionRequest): Promise<SessionSummary> {
  return requestJson<SessionSummary>("/api/sessions", {
    method: "POST",
    body: JSON.stringify(req),
  });
}

export function fetchSessionSnapshot(sessionId: string): Promise<SessionSnapshot> {
  return requestJson<SessionSnapshot>(`/api/sessions/${encodeURIComponent(sessionId)}`);
}

export function sendSessionCommand(
  sessionId: string,
  command: AgentCommand
): Promise<CommandOutcome> {
  return requestJson<CommandOutcome>(
    `/api/sessions/${encodeURIComponent(sessionId)}/commands`,
    {
      method: "POST",
      body: JSON.stringify(command),
    }
  );
}

export function subscribeSessionEvents(
  sessionId: string,
  afterSeq: number,
  onEvent: (ev: SessionEvent) => void
): () => void {
  const url = `/api/sessions/${encodeURIComponent(sessionId)}/events?after_seq=${afterSeq}`;
  const source = new EventSource(url);
  source.addEventListener("session_event", (msg) => {
    const parsed = JSON.parse(msg.data) as SessionEvent;
    onEvent(parsed);
  });
  return () => {
    source.close();
  };
}
