# Agent Harness Starter (全栈 Agent 护栏工程母版脚手架)

> **核心范式（Harness Engineering + Spec-Driven Development）**：
> 本脚手架专为**「人类零代码阅读、只审视自然语言与物理架构，100% 由 AI 编码闭环交付」**的新一代全栈 Agent 研发模式设计。
> 融合了 OpenAI *Harness Engineering*、Anthropic *Building Effective Agents*、`BloopAI/vibe-kanban`、`block/goose`、`0xPlaygrounds/rig`、`anomalyco/opencode` 与 `github/spec-kit` 的一线工业界实践。

---

## 一、 人类架构师只看哪三张面板？（Human Steering Cockpit）

在本仓库启动的任何全栈 Agent 项目中，人类无需翻阅 `.rs` 或 `.tsx` 实现源码，仅通过以下三处控盘：

1. **自然语言契约层**：[`CONSTITUTION.md`](CONSTITUTION.md)（最高架构宪法）与 [`specs/`](specs/)（按业务特性拆分的自然语言规格书）。
2. **真实物理架构拓扑图**：[`docs/architecture/topology.md`](docs/architecture/topology.md) —— 由 `harness/check-architecture.mjs` 直接扫描 `cargo metadata` 自动逆向生成的 Mermaid 依赖图与文件体积健康度报表（物理杜绝反向依赖与特性横向缠绕）。
3. **默认失败验收账本**：[`harness/features.json`](harness/features.json) —— 结构化验收状态表，只有通过 `pnpm run harness:verify` 全套机械门禁后才允许翻绿。

---

## 二、 四层物理隔离技术栈（零抽卡、零协议漂移）

| 层级 | 目录 | 技术标准件 | 机械化约束与架构职责 |
| :--- | :--- | :--- | :--- |
| **Tier 1: 契约真相层** | `crates/contracts` | `Serde` + `ts-rs` + `Schemars` | 闭合代数枚举（`SessionState` / `AgentCommand` / `SessionEvent`）。**唯一协议真相源**，禁止依赖任何内部包。 |
| **Tier 2: 薄 Agent 内核** | `crates/kernel` | `Tokio` Actor + `Rusqlite` (WAL) + `Reqwest` (`rustls`) | 追加式事件溯源（`EventStore`）、模型端口（`LlmProvider` + 零 Token 确定性回放器 `CassetteLlmProvider`）、强类型工具注册表（`ToolRegistry`）。 |
| **Tier 3: 平行特性层** | `features/feature-*` | 独立 Cargo Crates | 业务工具与领域编排。**铁律：任意两个 `features/*` 物理禁止互相依赖（Zero Cross-Feature Deps）**。内置 `feature-echo-agent` 黄金样板切片。 |
| **Tier 4: 无头宿主与前端** | `apps/server` & `apps/web` | `Axum 0.8` (SSE) + `React 19` (`Strict TS`) | 无头服务端暴露 Command + 带 `after_seq` 断点续传的 SSE 流；前端 100% 消费自动导出的 `shared/types.ts`。 |

---

## 三、 五道防 AI 腐化的机械铁笼（Day-0 Guardrails）

1. **跨端与大模型协议单源自动生成**：运行 `pnpm run contracts:export`，自动从 Rust 类型同时生成前端 [`shared/types.ts`](shared/types.ts) 与大模型工具定义 [`shared/schemas/tools.json`](shared/schemas/tools.json)，CI 强制检测零漂移。
2. **零逃生舱编译器红线**：Rust 端强制 `unsafe_code = "forbid"` 并 `deny` 所有生产代码 `.unwrap()` / `.expect()` / `panic!` / `todo!`；前端强制 `strict: true` 并拦截一切 `any` 与 `@ts-ignore`。
3. **单文件 400 行硬熔断**：任何手写源码超过 400 行直接构建报错，倒逼 AI 按高内聚拆分子模块，防止巨型上帝文件撑爆上下文。
4. **`AGENTS.md` 100 行渐进式披露预算**：机械拦截根导航文件膨胀，保持 AI 注意力高度聚焦。
5. **开箱即用时间旅行与审批门禁**：基于不可变 `SessionEvent` 事件日志，原生自带**高危工具人工审批暂停/恢复（`AwaitingApproval`）**与**任意历史序号一键分叉（`Fork @seq`）**。

---

## 四、 快速启动与全量验证

### 1. 一键运行机械门禁全检（无需配置任何外部 API Key）

```bash
pnpm install
pnpm run harness:sync     # 导出 shared/types.ts、tools.json 并刷新 docs/architecture/topology.md
pnpm run harness:verify   # 执行：协议漂移检查 + 架构分层/行数门禁 + Clippy 零警告 + Cassette 回放测试 + 前端严格构建
```

### 2. 启动本地无头 Agent 服务与可视化驾驶舱

```bash
# 终端 1：启动 Rust 无头服务端（默认使用零成本 Cassette 确定性回放引擎；配置 LLM_API_KEY 后自动切换真实大模型）
pnpm run dev:server

# 终端 2：启动 React 瘦客户端驾驶舱 (http://localhost:5173)
pnpm run dev:web
```

打开浏览器即可体验内置 **黄金切片（Golden Slice）**：
- 点击 **`Quick Verify 1`** 测试只读强类型工具自动闭环；
- 点击 **`Quick Verify 2`** 测试敏感工具自动冻结在 `AwaitingApproval` 并弹出人工批准/拒绝卡片；
- 点击任意事件卡片右上角的 **`Fork @#seq`** 体验事件溯源时间旅行分叉。

---

## 五、 公司新项目从本母版起步的标准流水线

1. 点击 GitHub 右上角 **`Use this template`** 创建新业务仓库；
2. 人类架构师在 `specs/` 下参照 [`specs/_templates/spec-template.md`](specs/_templates/spec-template.md) 编写新业务自然语言规格书，并在 `harness/features.json` 登记验收项（`"passes": false`）；
3. 让 AI 编码代理参照 `features/feature-echo-agent` 在 `features/` 下新增平行特性 Crate，跑通 `pnpm run harness:verify`；
4. 人类架构师审阅自动更新的 [`docs/architecture/topology.md`](docs/architecture/topology.md) 依赖图与界面交互效果，无需阅读代码即可签字合入。
