# Windchill 监听（Listener / Service Event）知识整理

> **深挖层**（`_` 前缀 = 非默认加载）：长文，含版本出处与证据。Agent 排障走 [persistence-events.md](persistence-events.md)，扩展点选型走 [event-listeners.md](event-listeners.md)；仅在需要版本依据或机制全文时读本文。

> **适用版本（文档明确）**
>
> | 能力 | 明确适用版本 / 出处 | 说明 |
> |------|---------------------|------|
> | 服务事件机制（`KeyedEvent` / `ManagerService.addEventListener` / 同步同事务派发） | PTC Help Center **Windchill 12.0.2.0**《Service Event Management》《Service Management》；**13.0.1.0** 仍保留同主题定制章 | 平台通用机制，11.x–13.x on-prem 定制实践与此一致；本仓参考会话以 `codebase.jar` 反编译交叉核实 |
> | 非建模 Listener Service（接口 + `StandardManager` + `wt.services.service.N`） | PTC Help Center **12.0.2.0**《Creating Non-Modeled Services for Listening》及子页；**13.0.1.0**《Create a Standard Service Class》 | 传统 on-prem 定制主路径；服务号需高于 OOTB 最大号 |
> | 多对象事件（`getEventTarget()` 可为 `WTCollection`；`PRE_MULTI_*` 弃用） | `PersistenceManagerEvent` Javadoc：**as of R8.0** | R8 起统一走单/多对象 `PRE_DELETE` / `PRE_MODIFY` 等 |
> | 注解监听（`@CustomEventListener` + `@Event`，CCD 编译） | PTC Help Center **Windchill+ 12.1.2 / 13.1.2**《Creating Custom Listeners》 | **Windchill+** 定制通道；与传统 `StandardManager` 并存，勿混部署方式 |
>
> 下文「经典路径」指 `StandardManager` + xconf/`wt.services.service.*`；「Plus 注解路径」单独成节。

> **来源**：本地分享页（save → PRE_MODIFY → WIP 监听链路，jar 反编译）+ PTC Help Center（WCCG Service Event / WCListeners）+ 社区实践要点。  
> Agent **排障路由**（优先）：[persistence-events.md](persistence-events.md)。  
> 扩展点一句：[extension-points.md](extension-points.md)（Listener 节）。本文偏人读 / 版本出处。

---

## 一句话结论

Windchill 监听不是 `save` 里写死的 `if`，而是 **事件键 → 事件分支 → 监听器回调** 的发布/订阅：业务服务（如持久化、WIP）在关键点 `dispatchVetoableEvent`，已注册的 `KeyedEventListener` **同步、同线程、同事务** 收到回调；抛异常即可否决并回滚。

---

## 1. 工作机制

### 1.1 三件套

| 角色 | 类型 | 职责 |
|------|------|------|
| 事件 | `wt.events.KeyedEvent` 及其子类（如 `wt.fc.PersistenceManagerEvent`） | 携带 `eventType` / `eventTarget`；用 `generateEventKey(...)` 生成订阅键 |
| 分支与派发 | `wt.events.KeyedEventBranch`（实现 `StandardKeyedEventBranch`）；由 `ManagerService` / `StandardManagerService` 驱动 | `addEventListener` / `dispatchVetoableEvent` / `dispatchVetoableMultiObjectEvent` |
| 监听器 | `wt.events.KeyedEventListener`；常用适配器 `wt.services.ServiceEventListenerAdapter` | 覆写 `notifyEvent` / `notifyVetoableEvent` / `notifyMultiObjectEvent` / `notifyVetoableMultiObjectEvent`（适配器里默认空实现） |

订阅只有一句：

```java
getManagerService().addEventListener(listener, SomeEvent.generateEventKey(...));
```

### 1.2 派发语义（官方约定）

摘自 PTC《Service Event Management》（12.0.2.0 WHC）：

- 某 event key 下的监听列表被 **无序遍历**，逐个 **同步** Java 调用。
- 回调跑在 **事件发出方同一线程、同一数据库事务** 内；监听器里的 DB 写操作计入该事务。
- **Pre 事件**：操作将发生，适合校验；抛异常 = **否决（veto）**。
- **Post 事件**：操作已完成，适合后处理；Post 阶段抛异常同样可导致事务失败回滚（与参考会话对 ACME 监听的观察一致）。
- 否决后，已通知过的监听器可用 catch/rethrow/`finally` 做清理；发出方须按事务规范回滚。

### 1.3 与「服务」的关系

- 可托管服务实现 `wt.services.Manager`；参考实现为 `wt.services.StandardManager`。
- 启动时覆写 `performStartupProcess()`：**在这里 `addEventListener`**（也可建队列等）。
- 服务由 `wt.properties` 的 `wt.services.service.<编号>=接口/实现类` 在 Method Server 启动时自动拉起；编号决定启动顺序（低→高），定制服务号应 **明显高于** 当前安装里 OOTB 最大号，且不重复（见《Service Management》）。

### 1.4 典型调用链：`PersistenceHelper.manager.save` → 监听

（参考分享页 + `StandardPersistenceManager` / `StandardWorkInProgressService` 反编译核对）

```text
PersistenceHelper.manager.save(obj)
  → StandardPersistenceManager.save
       isPersistent ? modify : store
  → modify
       → dispatchVetoableEvent(PRE_MODIFY)     ← 第一波监听回调
       → checkModify                           （仅 MODIFY 权限 + 已持久化；不查检出）
       → checkAttributes()
       → update → dispatchVetoableEvent(UPDATE) 等
       → dispatchVetoableEvent(POST_MODIFY)
            → StandardManagerService.dispatchVetoableEvent / MultiObject
                 → StandardKeyedEventBranch 按 key 通知所有 KeyedEventListener
                      → 如 WIP：notifyVetoableMultiObjectEvent
                           → validateModifiable(Workable)
                              CHECKED_IN 且不符合放行条件
                              → WorkInProgressException (wipResource/47)
```

要点：

- `save` **不做脏检查**；已持久化对象会走 `modify` → UPDATE。
- 「尚未检出，不能修改」来自 **WIP 服务挂在 `PRE_MODIFY` / `PREPARE_FOR_MODIFICATION` 上的监听**，不是 `wt.fc` 持久化层内建 `if`。
- 多对象路径上 event target 常为 `WTCollection`；WIP 监听覆写的是 `notifyVetoableMultiObjectEvent`，并强转集合后按 `Workable` 过滤。

---

## 2. 怎么定义（经典路径：非建模 Listener Service）

适用：**on-prem / 传统定制**，官方教程《Creating Non-Modeled Services for Listening》（WHC 12.0.2.0）及 13.0.1.0 示例页。无 InfoModeler 时按此四步即可；有 InfoModeler 时也可走「Creating a Listener Service」建模路径，事件订阅写法相同。

### 2.1 服务接口（几乎为空）

```java
package com.acme.listen;

import wt.services.Service;

public interface ListenService extends Service {
    // 可为空；用于 wt.services.service.N 的接口侧
}
```

### 2.2 Standard 服务类

- `extends StandardManager implements ListenService`
- **静态工厂** `newStandardListenService()`：`new` → `initialize()` → return（勿直接依赖裸构造）
- 覆写 `performStartupProcess()`：`getManagerService().addEventListener(...)`
- 监听器多用匿名/内部类继承 `ServiceEventListenerAdapter`，只覆写需要的 `notify*`

官方示例骨架（监听 `PRE_DELETE`，否决删除某类型，摘自 13.0.1.0 WHC，略整理）：

```java
public final class StandardListenService extends StandardManager implements ListenService {
    private static final String CLASSNAME = StandardListenService.class.getName();

    public static StandardListenService newStandardListenService() throws WTException {
        StandardListenService instance = new StandardListenService();
        instance.initialize();
        return instance;
    }

    @Override
    public String getConceptualClassname() {
        return CLASSNAME;
    }

    @Override
    protected void performStartupProcess() throws ManagerException {
        getManagerService().addEventListener(
            new ServiceEventListenerAdapter(CLASSNAME) {
                @Override
                public void notifyVetoableMultiObjectEvent(Object event) throws WTException {
                    PersistenceManagerEvent pmEvent = (PersistenceManagerEvent) event;
                    WTCollection targets = (WTCollection) pmEvent.getEventTarget();
                    // 按类型过滤后 throw new WTException("...") 即可否决
                }
            },
            PersistenceManagerEvent.generateEventKey(
                PersistenceManagerEvent.class.getName(),
                PersistenceManagerEvent.PRE_DELETE));
    }
}
```

项目里常见写法（与官方等价）：

```java
KeyedEventListener listener = new WCListenerEventListener(getConceptualClassname());
getManagerService().addEventListener(
    listener,
    WorkInProgressServiceEvent.generateEventKey(WorkInProgressServiceEvent.POST_CHECKOUT));
// 内部类 extends ServiceEventListenerAdapter，
// 在 notifyVetoableEvent 里 ((KeyedEvent) eve).getEventTarget() / getEventType() 再分发
```

### 2.3 覆写哪个 `notify*`

| 方法 | 何时覆写 |
|------|----------|
| `notifyEvent` | 非否决、一般通知 |
| `notifyVetoableEvent` | 单对象 vetoable；可 `throw` 否决 |
| `notifyMultiObjectEvent` | 多对象、非否决 |
| `notifyVetoableMultiObjectEvent` | 多对象 vetoable（持久化集合事件很常见） |

**必须**与派发侧一致：若发出方走 `dispatchVetoableMultiObjectEvent`，只覆写 `notifyVetoableEvent` 可能收不到。

### 2.4 回调内注意

- 先取 `((KeyedEvent) event).getEventTarget()`，再 `instanceof` / `subCollection(Type.class, true)` 过滤，避免对所有对象类型做重逻辑。
- 否决：抛 `WTException`（或业务子类）；勿吞异常后假装成功。
- 重逻辑（远程调用、大批量）宜 **入队列异步**，避免拖死 Method Server 事务（skill 亦同此建议）。
- 需要管理员会话时，用 `SessionContext` / `SessionHelper` 标准套路，并在 `finally` 恢复上下文（官方 Listen 示例有示范）。

---

## 3. 怎么配置与生效

### 3.1 注册服务（必须）

`xconfmanager` 写入 `site.xconf` 并传播到 `wt.properties`（官方《Register the New Service》，12.0.2.0）：

```bash
xconfmanager -t codebase/wt.properties \
  -s wt.services.service.4160=com.acme.listen.ListenService/com.acme.listen.StandardListenService \
  -p
```

约定：

- `4160` 仅示例；**换成当前环境未占用、且高于 OOTB 最大服务号的数字**。
- 值格式：`接口全名/实现类全名`。
- 项目实践常落在自有 `*.xconf`（如 `ext/.../conf/*.xconf`），再 `xconfmanager -i ... -p` 或整站 `-p`。

合并后核对：

```bash
# 或用仓库封装
wc config get wt.services.service.4160
```

在 `codebase/wt.properties` 中应能看到对应 `wt.services.service.*` 行。

### 3.2 部署步骤

1. 编译接口 + 实现类进 Windchill codebase（或项目模块部署流程）。
2. `xconfmanager -p`（或项目 `ant xconf`）。
3. **重启 Method Server**（服务仅在启动时 `performStartupProcess` 订阅事件）。
4. 用目标业务操作触发事件，查 Method Server 日志。

改监听逻辑但未改注册键：仍需重新部署 class并重启；仅改 xconf 编号/类名则必须再 `-p` + 重启。

### 3.3 调试开关（社区常用）

```properties
wt.services.verbose=true
wt.services.verboseEvents=true
```

开启后可在日志中看到事件派发 / 某 service 处理某 event key 的痕迹（具体文案因版本略有差异）。参考会话还提到 `ManagerServiceFactory.VERBOSE_EVENTS` 一类开关，以当前安装 `wt.properties` / 源码为准。

---

## 4. 常用事件（按服务）

事件含义由发出服务定义；下列为定制中最常见者。

### 4.1 持久化 `wt.fc.PersistenceManagerEvent`

| 常量 | 典型用途 |
|------|----------|
| `PRE_STORE` / `POST_STORE` | 新建前后 |
| `PRE_MODIFY` / `POST_MODIFY` | 修改前后（`save` 已持久化对象必经 PRE/POST_MODIFY） |
| `PREPARE_FOR_MODIFICATION` | 准备修改（WIP 等会挂校验） |
| `UPDATE` / `INSERT` | 落库过程中 |
| `PRE_DELETE` / `POST_DELETE` | 删除前后 |
| `PRE_REMOVE` / `REMOVE` | 从 datastore 移除相关 |

生成 key（两种写法在示例中均出现，以当前 javadoc 为准）：

```java
PersistenceManagerEvent.generateEventKey(PersistenceManagerEvent.PRE_MODIFY);
// 或
PersistenceManagerEvent.generateEventKey(
    PersistenceManagerEvent.class.getName(), PersistenceManagerEvent.PRE_DELETE);
```

### 4.2 检出/检入 `wt.vc.wip.WorkInProgressServiceEvent`

常见：`PRE_CHECKIN` / `POST_CHECKIN` / `PRE_CHECKOUT` / `POST_CHECKOUT` 等。  
平台自身也会订阅持久化事件做 `validateModifiable`（见 §1.4）。

### 4.3 版本 `wt.vc.VersionControlServiceEvent`

如 `NEW_VERSION`（修订等场景的项目监听常见挂点）。**检出也会派发**，回调须先判检出/工作副本，见 [event-listeners.md](event-listeners.md)。

### 4.4 其他

生命周期、文件夹移动、项目管理（EPP 期限/状态计算）等各有服务事件；扩展 OOTB 监听时优先 **继承官方 Service 并 `super.performStartupProcess()`**，避免丢掉 OOTB 订阅（见 PJL AutoCalc 类文档）。

---

## 5. Windchill+ 注解路径（另册）

**适用：Windchill+ 12.1.2 / 13.1.2 Help Center《Creating Custom Listeners》。**

```java
@CustomEventListener
public class WTPartCustomListener {

    @Event(eventClass = WorkInProgressServiceEvent.class,
           eventKey = WorkInProgressServiceEvent.PRE_CHECKIN)
    public void processPreCheckin(Object eventObject) throws Exception {
        // eventObject 为派发的事件对象
    }

    @Event(eventClass = WorkInProgressServiceEvent.class,
           eventKey = WorkInProgressServiceEvent.POST_CHECKOUT)
    public void processPostCheckout(Object eventObject) throws Exception {
    }
}
```

规则摘要：

- 类上 `@CustomEventListener`；方法上 `@Event(eventClass, eventKey)`。
- 同一方法可挂多个 `@Event`；**同一类内同一事件不得有两个处理方法**。
- 用 **CCD** 编译/部署模块；示例见 `<WT_HOME>\prog_examples\customization\CustomModule\...\customListeners\`。
- 处理顺序：按监听类名升序注册；多类听同一事件时按注册顺序执行。

与经典路径对照：注解路径 **不强调** 手写 `wt.services.service.N` + `performStartupProcess`；经典 on-prem 项目仍以 §2–§3 为主。

---

## 6. 实践要点与排障

| 现象 | 排查方向 |
|------|----------|
| 监听从不触发 | xconf 未 `-p`、服务号冲突、未重启 MS、`generateEventKey` 与发出方不一致、覆写了错误的 `notify*` |
| save 报业务异常 | 堆栈是否经 `dispatchVetoableEvent` / `ServiceEventListenerAdapter` → 是监听否决；经 `*.processors` / baseserver → 动作层校验 |
| 「尚未检出，不能修改」 | `wt.vc.wip.wipResource` / `INVALID_MODIFICATION`（常对应 key `47`）← WIP 监听，非 `save` 本身 |
| 后处理改了又被盖掉 | Post 事件时序；后续 OOTB 监听仍会跑；必要时换更晚的事件或队列 |
| 事务过长 / 锁等待 | 监听过重；改为队列异步 |
| 升级后服务不起 | OOTB 服务号重排导致定制号不再「更高」或冲突——每次大版本检查 `wt.services.service.*` |

堆栈分流口诀（来自参考会话）：

- 出现 `dispatchVetoableEvent` / `ServiceEventListenerAdapter` → **监听器**。
- 出现 `com.ptc.windchill...processors` / `baseserver` / `wt.adapter.enterprise` → **动作/处理器**，不是监听。

---

## 7. 与其它扩展点的边界

| 需求 | 更合适的手段 |
|------|----------------|
| 按钮显隐 | Filter，不是 Listener |
| Wizard 保存编排 | FormProcessor |
| 异步批量 | ProcessingQueue（可在 Listener 里 `addEntry`） |
| 仅某流程节点逻辑 | Workflow Expression |
| 改 OOTB 核心类 | 优先 Listener / 委派，避免整类覆盖 |

---

## 8. 参考链接

**PTC Help Center（版本写在 URL 中）**

- [Service Event Management（12.0.2.0）](https://support.ptc.com/help/windchill/cloud/r12.0.2.0/en/Windchill_Help_Center/WCCG_Serv_DevelopServerLogic_ServEventMgmt.html)
- [Service Management（12.0.2.0）](https://support.ptc.com/help/windchill/cloud/r12.0.2.0/en/Windchill_Help_Center/WCCG_Serv_DevelopServerLogic_ServMgmt.html)
- [Creating Non-Modeled Services for Listening（12.0.2.0）](https://support.ptc.com/help/windchill/cloud/r12.0.2.0/en/Windchill_Help_Center/WCListeners_CreatingNonModeledServices.html)
- [Create a Service Interface（12.0.2.0）](https://support.ptc.com/help/windchill/cloud/r12.0.2.0/en/Windchill_Help_Center/WCListeners_CreateServiceInterface.html)
- [Register the New Service（12.0.2.0）](https://support.ptc.com/help/windchill/cloud/r12.0.2.0/en/Windchill_Help_Center/WCListeners_RegisterNewService.html)
- [Create a Standard Service Class（13.0.1.0）](https://support.ptc.com/help/windchill/r13.0.1.0/en/Windchill_Help_Center/customization/WCListeners_CreateStdServiceClass.html)
- [Creating Custom Listeners — Windchill+ 12.1.2](https://support.ptc.com/help/windchill/plus/r12.1.2.0/en/Windchill_Help_Center/customization/WCListeners_Custom_wncplus.html)
- [Creating Custom Listeners — Windchill+ 13.1.2](https://support.ptc.com/help/windchill/plus/r13.1.2.0/en/Windchill_Help_Center/customization/WCListeners_Custom_wncplus.html)

**本仓**

- skill 扩展点表：同目录 `extension-points.md`
- 生效步骤：同目录 `deploy-activation.md`
- 参考分享页：`http://127.0.0.1:8000/api/sharepages/d117ab25a34245a4`（save / PRE_MODIFY / WIP 监听链路）
