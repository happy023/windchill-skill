# 前端 JS 平台层与 jsfrags（`PTC.*`）

长文证据版（目录树、147 个符号页清单、jar 常量池对照、`wc` 取证命令）：[`_frontend-js-platform.md`](_frontend-js-platform.md)。本文只留**可复用规律**。

## 目录分层

`codebase\netmarkets\javascript\` 是**平台自带**目录，**不是客制目录**：

```text
netmarkets/javascript/
├─ <业务域>/     change2 part wvs lwc dataops ato carambola …   按需 loadScript，非首屏全量
└─ util/         基础设施层，不是业务域
   ├─ main.js    ant -f jsfrag_combine.xml 的合并产物，全站引用
   ├─ jsfrags/   PTC 自研 JS 片段源码库（.jsfrag）
   ├─ js/        如 managedCollections.js
   └─ cad.js     被部分 JSP 直引
```

- 业务域 JS 首行常是 `PTC.navigation.loadScript('netmarkets/javascript/<域>/<x>.js')`；强制刷新用 `PTC.trail.loadScript(path)`。
- **`main.js` 同名多个**：平台 `com\ptc\core\ca\web\misc\main.js` ≠ `javascript\util\main.js`。
- 二开硬约束（平台 `packages.jsfrag` 原文）：只用 `PTC.*`；**Prototype.js 下一版移除**；底层第三方库随时可能变，优先平台 API。

## `.jsfrag` 与三条装载路径

`.jsfrag` = JavaScript fragment，**裸全局定义**（函数/赋值），不是类文件。装载三条路径：

| 路径 | 机制 |
|---|---|
| 全站合并 | 放 `codebase\netmarkets\javascript\util\jsfrags` → `ant -f jsfrag_combine.xml` → 进 `util/main.js` |
| 按需直引 | JSP / JS 直接 `<script src=.../x.jsfrag>` 或 `<%@ include ... %>`；**`.jsfrag` 不只在 `util/jsfrags/`**，如 `dataops/` 下也有 |
| 框架装载 | `begin.jspf` 经 `NmPresentationData.getScriptFiles()` 放出 |

子目录 = `PTC.*` 命名空间真身：`table/`≈`PTC.jca`、`tree/`、`attribute/`≈JSRenderer 全套、`action/`、`wizard/`、`infopage/`、`navigation/`、`util/`≈命名空间与工具。

**「我加的片段没生效」首选手段**：下载 `util/main.js` 核对片段在不在（`wc download`），而不是先猜引用路径。

## 客制全局 JS 挂点

官方唯一落点：`codebase/netmarkets/jsp/util/begin_custom.jspf`。**不要往 `util/jsfrags` 塞客制全局逻辑**（那是平台片段库）。

## 客制侧 `codebase/netmarkets/javascript/`

常见只有 `ext/`（PTC 约定的客制/扩展前缀）、可能另有 `ext5js/`、`part/`、`umeditor/`。里面多半是**第三方库**（ExtJS 5、UEditor、jQuery、Highcharts…），靠 JSP 手工 `<script src>` 引，与平台 `util/jsfrags` 不同源。看到一堆 `ext*.js` 别当成平台运行时。

## JCA 表格三段式（最常用）

```text
后端 @ComponentBuilder 出表配置 → JSP mvc:getComponentURL 引入 → 前端 JS 只操作已渲染实例
```

```jsp
<%@ taglib uri="http://www.ptc.com/windchill/taglib/mvc" prefix="mvc"%>
<jsp:include page="${mvc:getComponentURL('<Builder 类全名>')}"></jsp:include>
```

```js
Ext.getCmp(PTC.jca.table.getWTablePanelID("<Builder 类全名>")).getGridPanel();
PTC.jca.table.Utils.reload("<Builder 类全名>", {参数…}, true);
```

**JSP 里不手搓表格**（`new PTC.jca.WTablePanel(...)` 在真实项目 0 命中）。表格取数端点 `storeURL` 由**服务端下发**。

## PSB（产品结构浏览器）：几乎不可定制

PSB 是 **GWT 实现，官方明确不支持定制**；属性选项卡早期是 GWT 硬编码的，没有像信息页 Tab 那样的 action 可挂。可定制清单**按版本不同**，动手前先看现场版本 Help Center 的「Customizing Part Structure Browser」一节，不要照旧版本方案做。11.2 新增了下面这个唯一的表格挂点。

## PSB 属性选项卡挂自定义表格（11.2 新增）

在 `codebase\netmarkets\jsp\` 下建目录 → 放表格 JSP → `site.xconf` 挂属性 → `xconfmanager -Fp` → 重启 MethodServer。低于 11.2 无此挂点。

| 步骤 | 落点 |
|------|------|
| 1 | `codebase\netmarkets\jsp\<dir>\` 下建目录（官方样例用 `customTable`） |
| 2 | 同目录放 JSP（`customTable.jsp`），**页面级完整骨架**：`/netmarkets/jsp/util/begin.jspf` … `end.jspf`，开头 `request.setAttribute(NmAction.SHOW_CONTEXT_INFO, "false")` |
| 3 | `site.xconf` 加 `<Property name="displayCustomJSPInAttributesTab" overridable="true" targetFile="codebase/wt.properties" value="<dir>/<文件名不带.jsp>"/>` |
| 4 | `xconfmanager -Fp`（官方是 `-Fp`；只写 `-p` 的资料是简写） |
| 5 | 重启 MethodServer |

**取数不是 ComponentBuilder 三段式**，别套错模板。这里是 `jca:` 声明式：`jca:describeTable` 描述列 → `jca:getModel`（`serviceName` + `methodName` + `jca:addServiceArgument`）→ `jca:renderTable`。取数靠调一个平台 Java 方法（如 `PartDocServiceCommand.getAssociatedReferenceDocuments`），**不用写 Builder 类**。

- **对象从 `${param.oid}` 取**：PSB 以 `oid` 请求参数调 JSP，`jca:addServiceArgument value="${param.oid}"` 传给服务端方法。
- **一个 JSP 可放多个表格**，用 `<%@ include %>` 拼接即可（官方样例就是主 JSP 含 2 张表 + include 第三个 JSP 放第 3 张）。
- 表头走 RB：`<fmt:setBundle>` + `<fmt:message>`，勿硬编码中文。
- `configurable="true"` + `jca:setComponentProperty` 控制可选行/列行为；操作列用 `jca:describeColumn id="nmActions"` + `actionModel`（无操作时给 `EMPTY_ACTION_MODEL`）。

**坑**：官方样例代码块自身有笔误（`<jca:getModel>` 内多出一段孤立的 `value="${param.oid}" />` 文本），且 `NmAction` 未显式 import。别整段盲拷，按骨架重写。

来源: 在PSB中显示自定义表格.pptx p3–p5（内部课件）；Windchill 帮助中心《Displaying Custom Tables in PSB》r12.0.2.0 起各版本均有；"11.2 新增"见 Customization Guide 11.2 Release History

## 表格渲染事件（取数时机的判断依据）

表格出数是异步的，"拿不到数据"通常是没挂对事件，而非数据没到。

| 事件 | 目标对象 | 时机 |
|---|---|---|
| `renderTableStart` | `Ext.grid.GridPanel` | 平台开始渲染表格 |
| `renderTableEnd` | `Ext.grid.GridPanel` | 平台结束渲染表格 |
| `dataChanged` | `Ext.data.store` | 客户端收到一批数据 |
| `dataSourceComplete` | `Ext.data.store` | 收到最后一批数据 |
| `DSLoadingInterupted` | `Ext.data.store` | 只拿到部分数据 |
| `render` | `Ext.grid.GridPanel` | ExtJS 渲染完成 |
| `refresh` | `Ext.grid.GridView` | 追加行后视图刷新 |

```js
PTC.onReady(function () {
  Ext.ComponentMgr.onAvailable("<componentId>", function () {
    this.on("renderTableEnd", function () { /* DOM 已就绪 */ });
    this.getStore().on("dataSourceComplete", function () { /* 数据已全部到达 */ });
  });
});
```

用 `PTC.onReady` 不用 `Ext.onReady`（后者在 wizard step 里可能早于表格渲染）。异步 DataSource 表格的取舍见 [ui-components.md](ui-components.md)。

## `PTC.*` 高频 API

| 场景 | API |
|---|---|
| 表格实例 / 行增删 | `PTC.jca.table.getWTablePanelID(id)`、`PTC.jca.table.Utils.addRow / removeRow / reload` |
| 行内可编辑值保持 | `PTC.util.tableDataManager.registerTableListener(tableId)`（**不注册不生效**；删行需自行 `remove`） |
| 动作后刷新 | `PTC.action.on('objectsaffected', fn)` / `PTC.jca.table.Utils.onObjectsAffected(formResult)` |
| 向导步骤 | `PTC.onReady(fn)`（**优先，勿用 `Ext.onReady`**：wizard step 里表格可能未渲染）、`PTC.wizard.close()`、`PTC.wizard.isReady` |
| 表格加行 oid | `PTC.wizard.NEW_ROW_OBJ` |
| 信息页 tab | `PTC.infoPage.goTo / refreshTabs / handleTabChange`、`PTC.infoPage.myTab.*` |
| 按需加载 | `PTC.navigation.loadScript(src)` |
| 前端日志 | `PTC.log.error(msg, e)`；开日志 URL 加 `&jsLog=PTC.navigation` |
| 编码防 XSS | `PTC.util.HTMLEncoder` |

平台 Java 会**内联生成** `PTC.jca.table.Utils.reload(`、`PTC.util.downloadUrl(` 等调用给浏览器——「服务端驱动前端表格」是官方路径，可在依赖 jar 常量池里搜 `PTC.` 反查平台挂点。

## 核对

静态检索不够时用 windchill-cli（`run_skill(name="windchill-cli")`）：`wc shell "dir …\javascript\util\jsfrags"`、`wc download …\util\main.js`、`wc deploy <jsp/jsfrag>`（JSP/JS 不需编译）。服务器侧核对前**先 `wc profile list` 确认目标环境**，不自动执行写操作。