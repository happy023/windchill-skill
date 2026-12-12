# 流程模板 XML（NmLoader）结构

> **深挖层**（`_` 前缀 = 非默认加载）。日常走 [workflow-basics.md](workflow-basics.md)「LoadFile 流程模板 XML」；仅在解析/可视化/对比流程 XML 时读本文。

`loadFiles/**/workflow/*.xml` 是 Process Builder 官方导入/导出格式（NmLoader，DTD `standardX20.dtd`），可离线解析，不必连 MethodServer。

## 总体结构

根元素 `<NmLoader>`，文档顺序即对象创建顺序。流程 = 有向图：

- **节点**：`csvWf*TemplateBegin … csvWf*TemplateEnd` 成对块，或 `csvWfConnectorTemplate` 单元素。
- **连线**：`csvWfNodeTemplateLinkBegin … End`，用 `csvsourceNode` / `csvdestNode` 引用两端 `csvuniqueId`。
- Begin/End 之间的私有元素（变量、办理人、表达式）归属栈顶节点块。

属性均为 `csv*` 前缀字符串，按字段名做 int/bool 转换。

## 节点类型

| XML 标签 | API 类 | 含义 |
|---|---|---|
| `csvWfProcessTemplate` | `WfProcessTemplate` | 流程本身（根） |
| `csvWfAssignedActivityTemplate` | `WfAssignedActivityTemplate` | 人工任务 |
| `csvWfExprRobotTemplate` | `WfExprRobotTemplate` | 表达式机器人（`csvWfExpression` = Java 字符串） |
| `csvWfInternalMethodTemplate` | `WfInternalMethodTemplate` | 内部方法 |
| `csvWfSynchRobotTemplate` | `WfSynchRobotTemplate` | 同步等待 |
| `csvWfTimerTemplate` | `WfTimerTemplate` | 定时 |
| `csvWfProxyTemplate` | `WfProxyTemplate` | 子流程；`csvsubTemplate` = 另一流程**名称** |
| `csvWfConnectorTemplate` | `WfConnectorTemplate` | 起止/汇合：`csvtype`=START/END，`csvfunction`=AND/OR |

节点带 `csvxCoordinate` / `csvyCoordinate`；`csvuniqueId`（如 `wt.workflow.definer.WfAssignedActivityTemplate:55999230`）是全文件主键。

## 连线与分支

一条连线可有 1~N 个 `csvWfEventActionPair`；**`csvevent` = 该边分支标签**。人工任务出边事件名即路由结果（如同意/驳回）；自动节点多为 `COMPLETE`/`FIRE`/`START` 类固定动作。

- 节点 `csvroutingEvents`（`/` 分隔）是可出现的分支事件全集。
- `csvbackLoop=true` 表示回环边（驳回重办）。

## 节点私有元素

- 变量：`csvWfVariable`（过程级挂流程块，节点级挂各自块）。
- 办理人：`csvWfActorAssignee`（`csvactor`）/ `csvWfRoleAssignee`（`csvrole`）/ `csvWfVariableAssignee`（`csvvariable`）/ `csvWfPrincipalAssignee`（`csvprincipal`）。
- 表达式：`csvWfExpression` → `csvexprBody`。
- 其它：`csvWfAuditAction` / `VotingAction` / `ExceptionAction` / `Signature` / `RoleSetup` 等。

## 怎么解析

1. 按文档顺序用栈：`Begin` 压栈、`End` 弹栈；中间私有元素挂栈顶。Begin/End 是**同级兄弟**，不是嵌套。
2. 节点按 `csvuniqueId` 建 map；连线解析后再把 source/dest 解成节点引用。
3. XML handler 名对应服务端 `wt.workflow.definer.LoadWorkflow.createXxx`；库内模板走 `wt.workflow.definer` + `WfTemplateService`。

## 与关联流程 API

子流程节点在 XML 里是 `csvWfProxyTemplate`。运行时 `getAssociatedProcesses` 会把挂在同一 PBO 上的子流程实例一并返回——见 [workflow-basics.md](workflow-basics.md)「关联流程」。
