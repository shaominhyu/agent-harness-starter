# Feature Specification: 001 — Golden Slice (Echo & Guarded Ops Agent)

- **Feature ID**: `001-golden-echo-agent`
- **Target Crate**: `features/feature-echo-agent`
- **Status**: `Verified`

## 1. 业务意图与作用 (Purpose as the Repository Golden Slice)

本特性是母版脚手架内置的**唯一端到端黄金样板切片（Golden Slice）**。它不为特定业务耦合，而是为所有后续由 AI 编写的 `features/feature-*` 提供 1:1 可照猫画虎的活标尺，完整贯通：
1. Rust 强类型工具定义 → 自动生成 LLM JSON Schema 与前端 TS 类型；
2. 只读工具自动执行 vs. 敏感工具暂停进入 `AwaitingApproval` 等待人类前端点击审批；
3. 追加式事件溯源（SQLite Event Log）→ 任意 `seq` 节点一键分叉会话（Time-Travel Fork）；
4. `CassetteLlmProvider` 零 API Key 确定性回放测试闭环。

## 2. 工具契约清单 (Tool Contracts)

| 工具名称 | 入参结构 | 需人工审批 | 行为契约 |
| :--- | :--- | :--- | :--- |
| `inspect_workspace_metrics` | `{ scope: String }` | `false` | 只读查询当前工作区健康指标，立即执行并将结构化指标写入事件流。 |
| `execute_guarded_action` | `{ target: String, operation: String, reason: String }` | `true` | 高危变更示范工具。触发后状态机必须停留在 `AwaitingApproval`，经人类批准后才真正执行，拒绝则记录拒绝结果并由模型礼貌收尾。 |

## 3. 确定性验收场景 (Acceptance Scenarios)

1. **只读快速链路**：当用户输入不含变更意图（如普通提问或指标查询）时，Agent 自动完成 `inspect_workspace_metrics` 工具调用并进入 `Completed` 状态，全程无需人工介入。
2. **人工审批门禁链路**：当用户输入包含执行变更指令（例如包含 `"deploy"`、`"变更"`、`"执行"` 或 `"guarded"` 关键词）时，Agent 先调用指标检查，随后请求 `execute_guarded_action`，此时会话状态**必须精确停在 `AwaitingApproval`**；收到 `ApproveToolCall { approved: true }` 后执行工具并完成汇报；收到 `approved: false` 时跳过实际副作用并输出已取消说明。
3. **时间旅行分叉（Session Fork）**：在任意历史事件序号 `from_seq` 触发 `ForkSession`，系统必须创建一个精确克隆 `1..=from_seq` 历史事件的新独立会话，原会话事件流不受任何影响。
