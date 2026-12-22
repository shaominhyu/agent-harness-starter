# 特性自然语言规格书模板 (Spec-Driven Feature Template)

- **Feature ID**: `NNN-short-slug`
- **Target Crate**: `features/feature-<slug>`
- **Status**: `Draft | Approved | Verified`

## 1. 业务意图与边界 (Why & Scope)

用纯自然语言描述该 Agent 特性解决什么核心问题，以及**明确不做什么**。

## 2. 状态机与工具契约 (State Transitions & Tool Contracts)

| 工具名 (Tool Name) | 入参含义 | 是否需人类审批 (`requires_approval`) | 预期副作用 / 输出 |
| :--- | :--- | :--- | :--- |
| `example_tool` | 描述强类型字段约束 | `false` / `true` | 返回结构化摘要 |

## 3. 验收场景 (Acceptance Scenarios — Default-FAIL)

1. **场景 1（正常工具闭环）**：
   - **Given** 新建空白会话
   - **When** 用户发送自然语言请求 `"..."`
   - **Then** Agent 调用指定只读工具，事件流按序记录并流式推送最终回复。
2. **场景 2（高危动作人工拦截与恢复）**：
   - **Given** Agent 识别出需要执行受保护操作
   - **When** 发出 `ToolCallRequested (requires_approval = true)`
   - **Then** 会话状态必须冻结在 `AwaitingApproval`，直到收到人类 `ApproveToolCall` 指令才继续执行或安全中止。
3. **场景 3（异常与边界兜底）**：
   - 明确上游超时、限流（`Transient`）或非法入参（`Permanent`）时的可见状态表现。
