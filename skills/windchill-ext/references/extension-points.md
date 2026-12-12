# 扩展点说明

## Action / ActionModel

- Action 定义 type/name、command（class/method 或 url）、windowType、includeFilter。
- ActionModel 决定按钮挂在何处；只改 actions 未挂 model → 界面不可见。
- 文案走 RB（`WTListResourceBundle` 及语言包）。

反查：`actionModels` 中的 type/name → `actions.xml` → Filter / Processor / JSP。

## Filter（SimpleValidationFilter）

- 控制 ENABLED / DISABLED / HIDDEN。
- 在 xconf 以服务名注册，Action 通过 `includeFilter` 引用**服务名**（非随意类名字符串）。
- 改 Filter 后需 xconf 合并；未注册则过滤不生效。

## FormProcessor

- 通常继承 `DefaultObjectFormProcessor`，实现 `doOperation`（及可选 `preProcess` / `postProcess`）。
- 由 actions 的 `command class` + `method`（多为 `execute`）调度。
- 返回 `FormResult`；失败用 FeedbackMessage；注意权限 finally。

## ComponentBuilder

- `@ComponentBuilder("组件ID")`，实现 `buildComponentConfig` / `buildComponentData`。
- 由 mvc 配置 builder-scan 或显式 bean 注册。
- JSP：`${mvc:getComponentURL('id')}` 或等价组件引用。

## DataUtility

- xconf 注册 selector；列或软属性通过 `dataUtilityId` / `setDataUtilityId` 引用。
- 负责显示值、可编辑性、下拉等；与 Builder 常成对出现。

## Workflow Expression

- LoadFile 流程 XML 中表达式直接调用 Java 静态方法。
- 常见签名：`(WTObject pbo)` 或 `(ObjectReference self, WTObject pbo)`。
- 仓库有模板 XML ≠ 现网已导入或未被现场改过。

## Listener

- **排障先读** [persistence-events.md](persistence-events.md)：`save`/修改莫名失败时默认考虑事件监听（含 OOTB WIP），用堆栈分流监听 vs 处理器。
- 机制：事件键 → `addEventListener` → `notify*`；同步同事务，抛异常否决。
- 落地：`StandardManager.performStartupProcess` 订阅 + xconf `wt.services.service.N`；`-p` + 重启 MS。多对象常覆写 `notifyVetoableMultiObjectEvent`；过重逻辑改队列。

## SoftType / OIR / Lifecycle

- 类型与 IBA、编号规则、生命周期模板以 LoadFile 为源。
- Java 侧用内部名常量比较状态与属性；显示名不可当逻辑键。

## Persistable 模型

```text
手写 model（@GenAsPersistable）
  → JavaGen 生成 _Xxx（勿手改）
  → modelRegistry / descendentRegistry
  → DDL
  → 建模安装（非普通 javac）
```

## REST 与 MVC

| 通道 | 特征 | 注意 |
|------|------|------|
| Spring MVC | `@Controller` + `@RequestMapping`，常挂 `/ptc1` | 需 mvc 配置注册 |
| JAX-RS | `@Path`，xconf 写入 rest.properties | 不等于 WRS/OData |
| 自研 dispatcher | 非 OOTB（如某仓 `cal.jsp` + 注解 IoC） | 以当前仓入口为准，勿当平台标准 |

## Queue

- 代码 `addEntry` 成功不代表服务器已创建并启用队列。
- 队列名以项目常量为准；部署说明常要求手工建队列。
