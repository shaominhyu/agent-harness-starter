# AGENTS.md — AI Coding Agent Navigation Map

> **Progressive Disclosure Rule**: Keep this root map under 100 lines. Humans in this repository **never read or edit source code directly**—humans steer via `CONSTITUTION.md`, `specs/`, and `docs/architecture/topology.md`.

## 1. System of Record (Read Before Acting)

- [`CONSTITUTION.md`](CONSTITUTION.md) — **Immutable Architectural Laws** (layer boundaries, zero escape hatches, file size caps).
- [`docs/architecture/topology.md`](docs/architecture/topology.md) — **Auto-generated Dependency Graph** & crate health report (never edit manually).
- [`specs/`](specs/) — **Natural-Language Feature Specifications** (source of truth; code is a downstream compilation artifact).
- [`harness/features.json`](harness/features.json) — **Default-FAIL Verification Ledger** (tracks acceptance status).

## 2. Four-Tier Physical Topology

1. **`crates/contracts`** (`harness-contracts`): Pure data types, closed algebraic enums (`SessionState`, `AgentCommand`, `SessionEvent`), DTOs. Derives TypeScript types (`ts-rs`) and LLM Tool JSON Schemas (`schemars`). Depends on **zero** internal crates.
2. **`crates/kernel`** (`harness-kernel`): Thin Agent Runtime (`EventStore` SQLite WAL event-sourcing, `LlmProvider` trait + deterministic `CassetteProvider` + OpenAI-compatible HTTP provider, `ToolRegistry`, `Tokio` Session Actor). Depends **only** on `crates/contracts`.
3. **`features/*`** (e.g., `features/feature-echo-agent`): Isolated business capabilities & tools.
   - **IRON LAW**: Zero cross-feature dependencies (`feature-a` MUST NEVER depend on `feature-b`). May only depend on `crates/contracts` and `crates/kernel`.
4. **`apps/*`**:
   - `apps/server` (`harness-server`): Headless `Axum` HTTP + resumable SSE daemon & `export_contracts` binary.
   - `apps/web` (`@harness/web`): Thin `React + Strict TypeScript + Vite` cockpit consuming `shared/types.ts`.

## 3. Generated Contract Artifacts (DO NOT EDIT MANUALLY)

- `shared/types.ts` — Generated from Rust `crates/contracts` via `pnpm run contracts:export`.
- `shared/schemas/tools.json` — Generated LLM Tool Calling JSON Schemas via `pnpm run contracts:export`.

## 4. Fast Feedback Loop Commands

Run the fastest check first during iteration, and run the full gate before declaring any task complete:

- **Fast Rust typecheck (~1-2s)**: `cargo check --workspace`
- **Regenerate TS types & Tool Schemas + Topology**: `pnpm run harness:sync`
- **Architecture & file-size mechanical linter**: `pnpm run harness:arch`
- **Full mandatory verification gate**: `pnpm run harness:verify`
  *(Runs architecture linter, contract drift check, `cargo clippy -- -D warnings`, `cargo test`, and frontend strict `tsc` + ESLint + build.)*

## 5. Non-Negotiable Rules for Coding Agents

1. **Never bypass types or errors**: `unsafe`, `.unwrap()`, `.expect()`, `panic!`, `todo!`, TypeScript `any`, and `@ts-ignore` are mechanically blocked by CI.
2. **Keep files small**: Any `.rs`, `.ts`, or `.tsx` source file exceeding **400 lines** fails `pnpm run harness:arch`. Split cohesive submodules early.
3. **Spec-Anchored Changes**: New capabilities require a spec under `specs/` and deterministic Cassette/integration test coverage before flipping `harness/features.json`.
