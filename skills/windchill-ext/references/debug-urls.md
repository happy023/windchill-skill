# 自检与取证入口（改不生效时先走这里）

回答两类问题：**"这份配置到底从哪来 / 有没有被覆盖"**，以及 **"这段组件到底绑的是谁"**。

原则：先取证，再改代码。绝大多数"改了没生效"在这一层就能定位。

## 1. Navigator → Customization → Reports

平台自带的一组报表，**开箱即用，不需要新代码**：

| 菜单项 | 回答什么 |
|---|---|
| Find an Action | 某个 action 的完整定义 |
| Find an Action Model | 某个 actionModel 的结构与引用 |
| Available Attributes | 某类型可用属性的报表 |
| **Reload Action(s)** | **不重启刷新 action 配置**（UI 入口） |
| MVC Builder Search | 按 componentId 反查 Builder 类 |
| MVC Builder Scan Report | MVC 扫描结果，分 Mini / Full |
| Modeled Objects | 建模对象清单 |
| Javadoc | 平台 Javadoc |
| JSDoc | 平台 JavaScript 文档 |
| Tags | 平台标签库用法样例页 |

CLI 等价物：`windchill com.ptc.netmarkets.util.misc.NmActionServiceHelper`（WC10 记录，跨版本需确认）。

MVC 扫描报告需要打开 `log4j.logger.com.ptc.mvc.scan=INFO`。

**Carambola 调试工具受偏好开关控制**：Site → Utilities → Preference Management → `Client customization = true`。

## 2. Action Report

`/Windchill/app/#ptc1/netmarkets/jsp/carambola/tools/actionReport/action.jsp`

| 可检索维度 | 用来回答 |
|---|---|
| **Action Definition File** | 这个 action 是从**哪个 XML** 来的？我改的那份被读到了吗 |
| **Action Model File** | 哪个 actionModel 在引用它 |
| Action Name / Object Type | 按名字或按 objecttype 找 |
| Label / Tool Tip / Hot Key / Icon Path | 按显示属性找 |
| Dev Owner | 找责任人 |

结果列：`Icon` / `Label` / `Name` / `Type` / `Icon Path` / `Select Required` / `Dev Owner` / `actionDetails`。

**排查动作类问题的主力工具**：先按 `Action Definition File` 搜出自己的 action，确认平台认到的是自己那份。

## 3. Property Report

`/Windchill/app/#ptc1/netmarkets/jsp/property/propertyReport.jsp`

输入：`Type`（FQCN，如 `wt.part.WTPart`）+ **Flush Cache**（属性有缓存，改完不勾可能看不到结果）。

结果列：

| 列 | 回答什么 |
|---|---|
| **Data Utility** | 这个属性上**已经挂了**哪些 DataUtility |
| **Table View** | 已挂哪些表格视图 |
| **Validator** | 已挂哪些校验器 |
| **Conflicts** | 有没有冲突 |
| Logical Attribute | 是硬属性还是软属性（IBA） |

用途：写 DataUtility / Validator 前先在此确认 `component_id` 合法且未被占用；这是"配置合法值须有本轮依据"的取证处。

## 4. 信息页 JCA Debug + Action Model Report

信息页开 JCA Debug 后，顶部直接给出当前对象走的真实组件：

```text
Context Object            OR:wt.part.WTPart:196151
Navigator Delegate        com.ptc.core.components.infoPage.InfoPageNavigatorDelegate
ComponentConfigBuilder    <实际生效的 Info Builder>
ComponentDataBuilder      com.ptc.jca.mvc.components.DynamicComponentDataBuilder
```

右侧 **Action Model Report** 面板字段：

| 字段 | 回答什么 |
|---|---|
| **Overridden By** | 我的同名 model 是不是真的覆盖上去了 |
| **Definition File** | 当前生效的定义来自哪个文件 |
| **Overrides** | 该 model 又覆盖了谁 |
| Actions In Model | Order / Icon / Label / Name / Type |

面板右上角可直接跳 `Search for an action model` / `Search for an action`。

信息页相关背景见 [info-page.md](info-page.md)。

## 5. 直连入口（把问题一分为二）

| 用途 | URL |
|---|---|
| 直接打开某对象的信息页 | `/Windchill/app/#ptc1/tcomp/infoPage3?containerOid=<OID>&oid=<OID>` |
| 直接打开 MVC 组件 | `/Windchill/app/#ptc1/comp/<componentId>` |
| 直接打开 JSP | `/Windchill/app/#<servlet>/<path>.jsp` |

**用法**：绕过 action 直连组件 / 页面。直连能跑通 → 问题在 action 侧（Filter、RB、model 挂载）；直连也跑不通 → 问题在组件自身。

## 排查顺序

```text
1. 配置类问题  → Action Report（按 Definition File 搜）
                  / Action Model Report（Overridden By + Definition File）
2. 属性类问题  → Property Report（Data Utility / Validator / Conflicts 列）
3. 组件类问题  → MVC Builder Search → 直连 #ptc1/comp/<id>
4. 服务类问题  → 重启后仍不生效 → xconfmanager -p → 确认 properties 已合并 → 见 ops-commands.md
```

## 一条纪律

服务器侧核对前，先确认目标环境（`wc profile list`），不自动执行写操作。结论涉及具体配置值 / API 常量时，**以本轮现场取证为准**，不要凭记忆写成已验证。

---
来源：PTC《WC10 Client Customization-1》p31-32 / p64 / p169 / p184 与《Customization-2》p8 / p10。URL 路径随版本可能变化，以现场 Reports 菜单与部署 servlet 为准。
