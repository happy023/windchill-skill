# 事件监听（分析姿态）

与能力包说明书同构：平台中立，不穷举业务校验剧本。完整三条渠道与清单见仓库 `docs/capabilities/windchill/listeners.md`（若本机已装该文档）。

## 中立姿态

路径里出现 `dispatchVetoableEvent`、`addEventListener`、`ServiceEventListenerAdapter`、`generateEventKey`、`performStartupProcess`、`wt.services.service.N` 等时：

- 不得以「当前方法体没有某某业务校验」结案；
- 必须按三条注册渠道追「谁挂了相关事件键」，或写明本轮未枚举全；
- `find_callers` / `find_callees` 覆盖不了「启动注册 → 事件键」。

## 三条注册渠道

1. `wt.properties` → `wt.services.service.N`（xconf 合并）→ `performStartupProcess` 挂事件  
2. `codebase/service.properties`（xconf `Service` targetFile；多为 DataUtility / UI，不是持久化否决链）  
3. jar 内 `Standard*Service.performStartupProcess` 直接 `addEventListener`（常匿名 `ServiceEventListenerAdapter` + `generateEventKey`）

本仓 xconf 命中只是客制候选。用 `search_code` 搜事件键；现象词用 `also` 在命中类里筛。

## 常见事件键（非穷尽）

`PRE_STORE` · `POST_STORE` · `PRE_MODIFY` · `POST_MODIFY` · `PRE_DELETE` · `POST_DELETE` · `PREPARE_FOR_MODIFICATION` · `INSERT` · `UPDATE` · `NEW_VERSION`  
以本轮 `registerEvents` / 常量池为准，勿当全量契约。

### `NEW_VERSION` ≠ 一定是修订

**检出也会派发 `NEW_VERSION`**（工作副本是新的 iteration）。挂在该键上的 Listener 若按「凡 NEW_VERSION 即修订/升版业务」写，会在每次检出误触发。

对策：回调里先判对象是否处于检出 / 是否工作副本（`WorkInProgressHelper` / `STATECHECKOUTINFO` 等，以本轮 API 为准）；检出场景 `return` 或走另一分支。修订与检出语义见 [versioning-wip.md](versioning-wip.md)。

## 写新 Listener（落地配方）

排障是找「谁在听」，落地是反过来注册一个自己的：

```text
接口 extends wt.services.Service（可空，只作接口侧）
  → 类 extends StandardManager + getConceptualClassname()
  → 静态工厂 new + initialize()，勿直接裸 new
  → performStartupProcess() 内 getManagerService().addEventListener(listener, eventKey)
  → xconf 写 wt.services.service.<N>=接口全名/实现类全名 → xconfmanager -p
  → 编译部署 + 重启 Method Server（订阅只在启动时建立）
```

- **服务号 `<N>`**：取当前安装 OOTB 最大号之上、不重复；**大版本升级后必须复查**（OOTB 重排会让原定制号冲突或不再「更高」，表现为服务起不来）。
- **覆写哪个 `notify*` 必须与派发侧一致**：发出方走 `dispatchVetoableMultiObjectEvent`（target 常是 `WTCollection`）时，只覆写 `notifyVetoableEvent` 收不到。
- 事件键用 `XxxEvent.generateEventKey(...)`；部分 Event 有单参与「类名+常量」两种重载，以当前 javadoc 为准。
- 调试开关：`wt.services.verbose=true`、`wt.services.verboseEvents=true`，日志可见派发痕迹。
- 继承 OOTB 服务扩展时**务必 `super.performStartupProcess()`**，否则丢掉 OOTB 自带订阅。
- 回调内重逻辑（远程调用、大批量）改入队异步，勿拖长 Method Server 事务。
- 另有一条通道：**Windchill+** 的 `@CustomEventListener` + `@Event`（需 CCD 编译/部署），与传统 `wt.services.service.N` 并存，勿混用部署方式。

## 引申问题（只路由）

检出 · 检入 · 撤销检出 · 保存 · 删除 · 「改不动」 · 「未检出」→ 先按上面姿态追监听，再读实现。  
禁止「某业务 → 固定事件键 → 固定类」闭环。版本/检出 API 仍见 [versioning-wip.md](versioning-wip.md)。

需要**版本依据**（哪条渠道哪个版本可用、`PRE_MULTI_*` 何时废弃、Windchill+ 注解通道与经典路径的边界）或机制全文时，读深挖层 [`_listener-mechanism.md`](_listener-mechanism.md)。
