# Project Architectural Constitution (项目最高架构宪法)

> **定位**：本文件由人类架构师拥有。在本仓库采用的 **Harness Engineering（护栏工程）** 模式下，**人类不阅读、不手改任何业务实现代码**，仅通过自然语言规格书（`specs/`）、自动逆向架构拓扑图（`docs/architecture/topology.md`）与自动化验收报告控盘。任何编码 Agent 严禁修改或绕过本宪法确立的机械门禁。

---

## 第一条：四层单向物理隔离（Four-Tier Unidirectional Isolation）

仓库在物理编译单元（Cargo Workspace & pnpm Workspace）上强制划分为四层，**严禁逆向依赖与同层横向耦合**：

1. **`crates/contracts`（契约真相层）**
   - 存放所有领域闭合代数枚举（Tagged Enums）、事件帧结构、API 请求/响应 DTO 与显式错误分类。
   - 物理禁止依赖仓库内任何其他 Crate。
2. **`crates/kernel`（薄 Agent 内核层）**
   - 仅包含状态机 Actor 调度、追加式事件溯源接口（`EventStore`）、大模型网关契约（`LlmProvider` + 确定性录制回放器 `CassetteLlmProvider`）与强类型工具注册表（`ToolRegistry`）。
   - 仅允许依赖 `crates/contracts`；严禁引入重型黑盒 Agent 框架。
3. **`features/*`（平行特性层）**
   - 每个独立业务场景或垂直 Agent 能力拆分为 `features/feature-<name>` 独立 Crate。
   - **零横向依赖铁律**：任意两个 `features/*` 包之间物理禁止互相引用（由 `harness/check-architecture.mjs` 实时扫描 `cargo metadata` 强制拦截）。
4. **`apps/*`（无头宿主与瘦客户端层）**
   - `apps/server`：纯无头（Headless）`Axum` 服务，仅负责组装特性包、暴露 Command 接口与带 `seq` 断点续传的 SSE 事件流。
   - `apps/web`：纯展示与交互瘦客户端（Strict TypeScript + React），禁止在前端驻留任何核心 Agent 编排状态机。

---

## 第二条：单一契约真相源（Single Source of Truth Contracts）

- Rust `crates/contracts` 与工具入参结构体是全栈唯一的协议源头。
- 前端 TypeScript 类型（`shared/types.ts`）与喂给大模型的 Tool JSON Schema（`shared/schemas/tools.json`）**必须 100% 由 `export_contracts` 编译期自动导出**。
- 严禁手写或手动修改 `shared/` 目录下的生成文件；CI 中 `contracts:check` 发现任何未同步漂移即判定构建失败。

---

## 第三条：事件溯源与确定性回放（Event Sourcing & Deterministic Replay）

- **禁止仅存储覆盖式最新状态**：所有会话交互（用户输入、模型推理输出、工具调用请求、人工审批决议、工具执行结果、状态机跃迁）必须作为不可变事件（Immutable `SessionEvent`）追加写入 `EventStore`。
- **原生支持断点续跑与时间旅行**：任何会话状态必须能由事件流重放（Fold/Replay）唯一还原，并原生支持基于任意 `seq` 节点的会话分叉（`ForkSession`）。
- **零 Token 回归闭环**：所有核心特性必须提供基于 `CassetteLlmProvider` 的确定性回放测试，确保架构与状态机回归测试在毫秒级、无外部 API 密钥环境下 100% 可重复跑通。

---

## 第四条：零逃生舱与上下文防腐门禁（Zero Escape Hatches）

以下红线由编译器与 `harness/check-architecture.mjs` 机械化执法，业务开发 Agent 无权关闭：

1. **禁止崩溃与内存逃生舱**：Rust 生产代码强制开启 `unsafe_code = "forbid"`，并对 `unwrap_used`、`expect_used`、`panic`、`todo`、`dbg_macro` 执行 `deny` 级别拦截；所有错误必须通过显式 `Result<T, DomainError>`（区分 `Transient` 瞬态可重试错误与 `Permanent` 终态错误）传播。
2. **禁止前端类型逃生舱**：TypeScript 强制开启 `strict: true` 与 `noUncheckedIndexedAccess: true`，静态门禁全面拦截 `: any`、`as any`、`@ts-ignore`、`@ts-expect-error`。
3. **单文件 400 行硬熔断**：任何手写源码文件（`.rs` / `.ts` / `.tsx`）超过 **400 行** 直接触发构建失败，强制按高内聚职责拆分子模块，防止巨型上帝文件污染 AI 上下文窗口。
4. **验收账本只读纪律**：未通过 `pnpm run harness:verify` 全量验证前，严禁将 `harness/features.json` 中的验收项标记为通过。

---

**Version**: `1.0.0` | **Ratified**: `2026-12-22`
