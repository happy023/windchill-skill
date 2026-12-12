# 流程任务要点（平台）

短事实，供方案/排障时建立默认模型；模板与表达式以当前仓为准。

## Activity 与 WorkItem

- 流程模板上一个**节点**对应一个 **Activity**。  
- 若该活动有多个处理人，每人一个 **WorkItem**；通常全部（或按路由规则）完成之后 Activity 才完成。  
- 节点上的「转变」往往在相关 WorkItem 都处理完后才走。  
- 任务变量改了界面不显示：常见原因是更新了 Activity 未落到 **WorkItem**（或未以正确用户/权限写回）；改展示数据应写到当前 WorkItem。

## ProcessData：变量读写

模板 **Variables 表**只做**声明**（类型、可见、默认、`Initialize From` / `Copy Into`）。运行时数据在 **`ProcessData`**，经 `WfProcess` / `WfActivity` 的 **`getContext()`** 读写。

| API | 用途 |
|-----|------|
| `getContext().getValue(name)` | 读流程/活动变量 |
| `getContext().setValue(...)` + 常 `PersistenceHelper.manager.save` | 写流程/活动变量 |
| 表达式正文里 `varName = …` | 改表达式编译类字段；机器人结束时参与**返回变量回写** |

| 对象 | 典型用途 |
|------|----------|
| `WfProcess.getContext()` | `primaryBusinessObject`、条件路由用的布尔/字符串 |
| `WfActivity.getContext()` | 任务页可见变量、驳回列表等 |

人工任务常用 **Initialize From**（启动时从流程拷到活动）和 **Copy Into**（完成时从活动拷回流程）。任务页「意见」**不是**普通字符串变量，用 `ProcessData.getTaskComments()`（见下「按路由必填意见」）。

模板 XML 挂点（`csvexpression`）：`_ROBOT_EXPRESSION_`（表达式机器人）、`START` / `COMPLETE`（活动起止）、具体路由名（转换）、连接器 `csvautoRoutingExpression`（`result = "分支名"`）。

## 表达式机器人：setValue 被回写盖掉

执行顺序（简化）：

1. 表达式正文跑（含 `needXxx = false`、调 Java 门面等）。
2. 门面里 `process.getContext().setValue` + `save` → 库里可能已是目标值。
3. 机器人结束 → 生成类底部「返回变量」把表达式**字段**同步到流程。
4. 若字段仍是正文初值 → **盖掉**步骤 2 的 save。

**对策：** 成功分支在表达式里**显式赋字段**；或门面把结果放 Map，表达式 `get` 后再赋字段。复杂副作用放 Facade，表达式只调一行并赋最终路由字段。

**不是**改成写活动 context 就能绕过——机器人上 `getContext()` 通常仍指向父流程变量。

其它：

- 模板未声明变量 → `setValue` 报错。
- 并行多个表达式机器人改同一变量 → 后写覆盖先写；必要时 `setDirty(self, "varName")`。
- 改 Team 后写 process → 须 `refresh(process)` 再 save（乐观锁）。
- 启流 / Delegate / 业务改在跑流程：**没有**机器人结束回写盖写问题；读 `getValue` 始终可靠。
- 人工活动变量回流程主要靠 **Copy Into**；并行「只传播被改过的局部变量」规则**不适用于**活动。

## 表达式源码与编译缓存

| 层 | 位置 | 说明 |
|----|------|------|
| **源码（权威）** | 库 `WfExpression.exprBody` | 挂在模板节点（机器人、transition、路由、同步等） |
| **磁盘缓存** | `<WT_HOME>/codebase/wt/workflow/expr/` | 按需生成的 `.java` / `.class`，删了会再编 |

- 清 `expr` 只删编译产物；类名绑 `WfExpression` 持久化身份（与 `ida2a2` / OID 相关），对象不变 → 再生**同名**属预期。
- 想换类名：须改模板导致新建/替换 `WfExpression`；单纯清缓存不够。
- 集群**每个节点**都清：停 MS → 删 `expr` → 启动后按库重编。
- 已跑实例跟启动时模板；清缓存不改老实例语义。改线上行为要检入新模板并确认新启动进程用新版。

## 按路由必填意见

| 诉求 | 纯勾选？ | 做法 |
|------|----------|------|
| 整个活动意见一律必填 | 可 | 活动/任务级必填 |
| **仅某路由**才必填 | **否** | 挂该路由对应 **Transition** 表达式 |

```java
WfAssignedActivity activity = (WfAssignedActivity) self.getObject();
ProcessData actData = activity.getContext();
String comments = actData.getTaskComments();
if (comments == null || comments.trim().length() == 0) {
    throw new WTException("选择该路由时必须填写意见。");
}
```

- `getTaskComments()` 可能为 null，先判空再 trim。
- 挂错转换（Complete vs 具体路由）等于没校验；英文路由空格常变下划线。
- 抛 `WTException` / `FailedTransitionException` 可阻断完成；转换校验在点完成时触发，即时 UI 红星通常要改任务表单。
- 意见若走自定义字符串变量，改判该变量即可。

## 关联流程：getAssociatedProcesses 含子流程

`WfEngineHelper.service.getAssociatedProcesses(pbo, state, container)` 返回的是 **PBO 上关联的全部流程实例**，不只用户点「启动」的那条主流程：主流程里经子流程节点（`WfProxy`）拉起、且仍挂在同一 PBO 上的子流程也会出来。

若目的是「拿**某条**流程（主或具名子流程）上的节点 / 投票 / 变量」：

1. 可先用 `WfState.OPEN_RUNNING` 收窄，不够再退回全状态。
2. **按流程模板名**（`proc.getTemplate().getName()`）白名单过滤；名称以现网 / 导入 XML 为准，一字不差（常有正式名与带前缀副本并存）。
3. 在过滤结果里再按创建时间取最新（或业务规则）。
4. 拿到目标 `WfProcess` 后再查活动、投票、`getContext()`。

```java
QueryResult qr = WfEngineHelper.service.getAssociatedProcesses(pbo, WfState.OPEN_RUNNING, null);
WfProcess best = null;
Timestamp bestTs = null;
while (qr.hasMoreElements()) {
    WfProcess proc = (WfProcess) qr.nextElement();
    String name = proc.getTemplate() == null ? null : proc.getTemplate().getName();
    if (!TARGET_TEMPLATE_NAME.equals(name)) {
        continue; // 子流程或其它关联流程
    }
    Timestamp ts = proc.getPersistInfo().getCreateStamp();
    if (best == null || (ts != null && (bestTs == null || ts.after(bestTs)))) {
        best = proc;
        bestTs = ts;
    }
}
```

- **勿**只按「最新一条 / 第一条进行中」：子流程后创建会抢走「最新」。
- `OPEN_RUNNING` **不排除**仍在跑的子流程。
- **勿**用「结果条数 == 1」当无子流程的依据。
- 取主流程节点与取某子流程节点同一套路，差别只在过滤用的模板名。

## 其它

- 并行多任务时，产品可配置「单独驳回」等行为，以流程模板与版本为准。  
- 后台线程（队列、定时）常常**没有**前台用户的 locale/时区上下文；时间格式化勿照搬前台「已是用户时区」假设。
- **表达式报错会走错误处理活动任务**；若该活动任务解析不出可用处理人，流程会回到原报错表达式并**反复循环**。现象是任务不结束、同一节点反复报错——先查错误处理活动的办理人解析（角色/变量/表达式），不是先怀疑机器人逻辑。

## 工作流专用队列

引擎侧常见队列：`WfPropagationQueue`（流转）、`WfUserWorkQueue`（机器人/表达式等用户工作）、`WfScheduleQueue`（定时/期限）。重业务、易堵的模板宜与默认队列隔离。

**打开专用队列（站点级示例）：**

```text
xconfmanager -s wt.workflow.engine.dedicatedQueueMode=all -t codebase/wt.properties -p
# 模式常见：none / propagation / userWork / all（以现网合法值为准）
# 可选：wt.workflow.engine.deleteQueueWhenClosing=true
# 可选：wt.queue.max.processQueues=<上限>（默认偏小，专用队列多时需加大）
```

模板上勾选 **「设置专用队列」** 后，新启的流程实例会按模板 `IDA2A2` 生成名如 `WfPropagationQueue_<id>` / `WfUserWorkQueue_<id>` 的队列。

**入队优先级（高 → 低）：**

1. **节点/代码显式指定队列**（表达式或 Helper 入队时写死队列名）  
2. **模板「设置专用队列」**  
3. **系统默认引擎队列**

排障：队列卡住先看条目落在哪个 `ProcessingQueue`、是否模板专用名；勿只盯默认 `WfUserWorkQueue`。集群下条目可能被其他 BG/MS 领取，见 [ops-commands.md](ops-commands.md)。

## 库表落点（要直接查流程数据时）

运行时主链（WC10.2 活体 join 全命中；旧 PPT「`WorkItem.IDA3A4`→ECA」已证伪，0 命中）：

```text
WorkItem --IDA3A4--> WfAssignedActivity --IDA3PARENTPROCESSREF--> WfProcess --IDA3A5--> WfProcessTemplate
WorkItem --IDA3C4--> WfAssignment --IDA3A4--> WfAssignedActivity
```

| 表 | 列 | 含义 |
|----|----|------|
| `WfProcess` | `BUSINESSOBJREFERENCE` / `IDA3A5` / `STATE` | PBO 引用串 / 流程模板 / 流程状态 |
| | `IDA3C7` | → 用户任务队列（名常为 `WfUserWorkQueue_<id>`，落 `ProcessingQueue`；勿死记 Shared 类名） |
| | `IDA3D7` | 流转/传播队列（实验室可全 null） |
| `WorkItem` | `CLASSNAMEKEYB4` + PBO 串 / `IDA3A4` / `IDA3C4` / `STATUS` | PBO / → **`WfAssignedActivity`** / → `WfAssignment` / 任务状态 |

- **PBO 的 `VR:…:id`：id = 版本分支 id**（`BRANCHIDITERATIONINFO`），不是 iteration/master 主键。按 VR 反查对象沿分支取最新 iteration。
- 任务卡死：先 `WorkItem`→活动→进程，看 `STATUS` / 分配 `COMPLETE`，再查表达式与办理人；包名注意 `wt.workflow.work`（WI/活动/分配）与 `wt.workflow.engine`（进程）。

## LoadFile 流程模板 XML（NmLoader）

`loadFiles/**/workflow/*.xml` 为 Process Builder 官方导入格式（根 `<NmLoader>`，DTD `standardX20.dtd`），可离线解析，不必连 MethodServer。节点类型与栈解析细表见深挖层 [`_workflow-nmloader.md`](_workflow-nmloader.md)。

- 节点：`csvWf*TemplateBegin/End` 成对块，或 `csvWfConnectorTemplate`；带 `csvuniqueId` 与坐标。子流程引用 = `csvWfProxyTemplate`（`csvsubTemplate` = 子模板名）。
- 连线：`csvWfNodeTemplateLink*`，`csvsourceNode`/`csvdestNode` 引用 uniqueId；边上 `csvWfEventActionPair` 的 **`csvevent` = 分支标签**（人工任务出边即路由结果）。
- 办理人：`csvWfActorAssignee` / `Role` / `Variable` / `Principal`；表达式在 `csvWfExpression` / `csvexprBody`。
- 解析：按文档顺序栈处理 Begin/End（同级兄弟，非嵌套）；`csvuniqueId` 建 map 再挂连线。
