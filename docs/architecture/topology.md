# Live Architecture Topology (自动逆向架构拓扑图)

> **DO NOT EDIT MANUALLY** — Generated automatically from ground-truth `cargo metadata` by `pnpm run harness:topology`.
> Human architects audit this diagram to verify zero upward leaks and zero cross-feature coupling without reading raw code.

## 1. Physical Dependency Graph

```mermaid
flowchart TD
  subgraph T4["Tier 4: Host Shells & Thin Clients"]
    harness_server["harness-server<br/>(apps/server)"]
  end
  subgraph T4_WEB["Tier 4: Frontend Cockpit & Generated Contracts"]
    web_cockpit["@harness/web<br/>(apps/web)"]
    shared_artifacts["shared/types.ts & schemas/tools.json<br/>(Compile-Time Generated)"]
  end
  subgraph T3["Tier 3: Parallel Features (Zero Cross-Feature Deps)"]
    feature_echo_agent["feature-echo-agent<br/>(features/feature-echo-agent)"]
  end
  subgraph T2["Tier 2: Thin Agent Kernel (Actor + EventStore + LlmProvider)"]
    harness_kernel["harness-kernel<br/>(crates/kernel)"]
  end
  subgraph T1["Tier 1: Pure Contracts & Algebraic Types"]
    harness_contracts["harness-contracts<br/>(crates/contracts)"]
  end

  harness_server --> feature_echo_agent
  harness_server --> harness_contracts
  harness_server --> harness_kernel
  harness_kernel --> harness_contracts
  feature_echo_agent --> harness_contracts
  feature_echo_agent --> harness_kernel
  web_cockpit["@harness/web (React Strict TS)"] -. "SSE + HTTP (shared/types.ts)" .-> harness_server
  harness_contracts -. "export_contracts (ts-rs / schemars)" .-> shared_artifacts["shared/types.ts & tools.json"]
  web_cockpit --> shared_artifacts
```

## 2. Workspace Crate Inventory

| Crate | Path | Tier | Internal Dependencies |
| :--- | :--- | :--- | :--- |
| `harness-server` | `apps/server` | **APP** | `feature-echo-agent`, `harness-contracts`, `harness-kernel` |
| `harness-contracts` | `crates/contracts` | **CONTRACTS** | _(none)_ |
| `harness-kernel` | `crates/kernel` | **KERNEL** | `harness-contracts` |
| `feature-echo-agent` | `features/feature-echo-agent` | **FEATURE** | `harness-contracts`, `harness-kernel` |

## 3. Source File Context-Budget Health (Hard Cap: 400 Lines)

| File | Lines | Budget Used |
| :--- | :--- | :--- |
| `crates/kernel/src/actor.rs` | 333 / 400 | 83% |
| `crates/kernel/src/store_sqlite.rs` | 294 / 400 | 74% |
| `apps/web/src/App.tsx` | 287 / 400 | 72% |
| `harness/check-architecture.mjs` | 284 / 400 | 71% |
| `crates/kernel/src/llm.rs` | 280 / 400 | 70% |
| `apps/server/src/lib.rs` | 249 / 400 | 62% |
| `features/feature-echo-agent/src/lib.rs` | 243 / 400 | 61% |
| `crates/contracts/src/lib.rs` | 182 / 400 | 46% |
| `crates/kernel/src/tools.rs` | 145 / 400 | 36% |
| `apps/web/src/EventTimeline.tsx` | 132 / 400 | 33% |
| `apps/server/src/bin/export_contracts.rs` | 124 / 400 | 31% |
| `apps/web/src/api.ts` | 78 / 400 | 20% |
