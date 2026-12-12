# 持久化与事件监听（排障路由）

**用途**：遇到 `save` / 修改 / 删除「莫名报错或副作用」时，**先考虑事件监听**，再下结论。  
不是 Listener 写法教程。

检出 API 本身见 [versioning-wip.md](versioning-wip.md)；扩展点选型见 [extension-points.md](extension-points.md)。

## 默认假设（易漏）

`PersistenceHelper.manager.save` / `store` / `modify` / `delete`（及同类持久化入口）在落库前后会 **派发 vetoable 事件**。  
已注册的监听器（**含 OOTB**，如 WIP）与发出方 **同线程、同事务** 回调；抛异常 → 整笔失败回滚。

因此：

- 报错栈顶在业务 Helper / `save` **不等于**规则写在 `save` 里。
- 「未检出不能改」类错误常来自 **WIP 挂在 `PRE_MODIFY` / `PREPARE_FOR_MODIFICATION` 上的监听**，不是 `StandardPersistenceManager.checkModify`（后者 primarily 查 MODIFY 权限 + 已持久化）。
- `save` **不做脏检查**：已持久化对象会走 `modify` → UPDATE，即使属性未改。

## 何时必须想到监听

| 症状 | 优先排查 |
|------|----------|
| 直接 `save`/`modify` 失败，文案含未检出 / 不能修改 / 业务校验 | 持久化事件上的监听（OOTB + 项目） |
| 保存成功但连带改了别的对象、写了日志、拦了删除 | `POST_*` / 项目 Listener |
| 同样 API 有的对象过、有的不过 | 监听里按类型 / SoftType / 状态分支 |
| 用户操作报错，堆栈经 Method Server 服务事件 | 同上，勿只盯 FormProcessor |

**不必**一上来就查监听：纯 UI 显隐（Filter）、Wizard 入参校验（FormProcessor 前半）、明显的权限 `NotAuthorizedException` 且栈在 ACL——先按对应扩展点。

## 堆栈分流（先看栈再搜代码）

| 栈特征 | 含义 | 下一步 |
|--------|------|--------|
| `dispatchVetoableEvent` / `dispatchVetoableMultiObjectEvent` / `ServiceEventListenerAdapter` / `KeyedEventListener` | **监听否决或监听内逻辑** | 按 event key 查 `addEventListener`；核对 OOTB 服务（如 `StandardWorkInProgressService`） |
| `wt.vc.wip` / `WorkInProgressException` / `wipResource`（如 key `47`） | WIP 监听拦修改 | 对象是否工作副本 / `STATECHECKOUTINFO`；见 versioning-wip |
| `*.processors` / `baseserver` / `wt.adapter.enterprise` | **动作/处理器**前置校验 | 查对应 Processor / Validator，不是 Listener |
| 仅 `checkModify` / ACL | 权限或未持久化 | 权限与 OID，不是检出监听 |

无用户提供的**完整堆栈 + 资源编号/RB key**定位；无栈时先假设「可能是监听」，用日志 / 复现补栈，避免只改调用点。

## 调查顺序（有栈或可复现时）

```text
1. 确认入口：save / store / delete / checkin / revise …
2. 栈分流（上表）→ 监听 or 处理器 or 权限
3. 若是监听：事件键（如 PersistenceManagerEvent.PRE_MODIFY）
     → 仓库搜 addEventListener / generateEventKey / 该 Event 类
     → 同时想到 OOTB（WIP 等），勿只搜 ext.*
4. 读回调：覆写的是 notifyVetoableEvent 还是 notifyVetoableMultiObjectEvent
     （多对象派发时 target 常为 WTCollection）
5. 结论写清：哪次事件、哪个监听类、否决条件；再提修复（改监听 / 先检出 / 换 API）
```

## 机制一句话（够用即可）

```text
服务启动 performStartupProcess → addEventListener(listener, eventKey)
业务操作 → dispatchVetoableEvent(event, key)
  → 同步调用各 listener.notify* → throw 则回滚
```

注册形态常见：`wt.services.service.N=接口/StandardXxxService`（xconf + 重启）。  
怎么写新 Listener、服务号怎么选：需要落地定制时再查仓内现有服务或官方 WCListeners；**排障阶段先定位是谁在听。**
