# Windchill 前端 JS 平台层与 jsfrags 参考

> **深挖层**（`_` 前缀 = 非默认加载）：长文证据版。Agent 日常走 [frontend-js.md](frontend-js.md)，仅在需要全量符号清单、jar 常量池对照或版本出处时读本文。

> 作用范围：Windchill 10.2 客户端架构（NetMarkets / JCA / ExtJS）的 `codebase\netmarkets\javascript\` 目录与 `util/jsfrags` 机制。
> 样本：[ACME]（主项目 `D:\path\to\customer-project-a`）、[客户BOP]（联合项目 `D:\path\to\customer-project-b`）。
> 证据类型标注：**[代码事实]** 本仓源码/配置 ｜ **[文档内容]** 官方帮助文档或 jsdoc 页面 ｜ **[平台知识]** 依赖 jar 常量池或 skill 正文。
> 实务入口：[frontend-js.md](frontend-js.md)。

## 0. 结论速览

1. `codebase\netmarkets\javascript\` 是**平台自带的前端 JS 根目录**，不是客制目录。两层结构：**按业务域命名的按需加载脚本**（`change2/`、`part/`、`wvs/`、`lwc/` …）+ **`util/` 基础设施层**（`main.js` 合并产物、`cad.js`、`js/`、`jsfrags/`）。
2. `util/jsfrags/` 是 PTC 自研前端 JS 的**片段源文件库**（`.jsfrag` = JavaScript fragment），构建期由 `ant -f jsfrag_combine.xml` 合并进 `util/main.js` 供全站使用。
3. `PTC.*` 命名空间（147 个 jsdoc 符号页）的真身就在 `util/jsfrags/` 各子目录里：`table/`≈JCA 表格、`tree/`、`attribute/`≈JSRenderer 全套、`action/`、`wizard/`、`infopage/`、`navigation/`、`util/`≈命名空间与工具。
4. ACME 仓**没有任何 `.jsfrag`、也没有 `util/jsfrags`**；`codebase/netmarkets/javascript/` 只有 4 个客制目录，装的是第三方库（ExtJS 5、UEditor 等），靠 JSP 手工 `<script src>` 引。
5. 客制全局 JS 的官方挂点是 `codebase/netmarkets/jsp/util/begin_custom.jspf`（不是往 jsfrags 里塞）；ACME 恰好有该文件。

## 1. 分析方法（可复用）

### 1.1 jsdoc 源码页的路径编码反推

文档库 `Windchill10前端js文档` 的 `symbols/src/` 里，文件名是**安装路径的编码**（`:` `\` `.` → `_`）：

```
C__ptc_Windchill_10.2_Windchill_codebase_netmarkets_javascript_util_jsfrags_table_rowUtils.jsfrag.html
  → C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript\util\jsfrags\table\rowUtils.jsfrag
```

**没有服务器访问权时，也能反推出平台 codebase 的目录树与文件名**。子目录在编码名里体现为 `jsfrags_table_`。

### 1.2 目录列举要按字母切片

单次列举有条数上限，且**报 `truncated:false` 时仍可能只列前 100 条**——判断完整性看 `count` 与 `entries` 长度是否一致。本次用到的切片：

```
symbols/PTC.*                                  → count=147
symbols/PTC.[o-r]*                             → 12
symbols/PTC.[s-z]*                             → 35
*netmarkets_javascript_*                       → count=325
*netmarkets_javascript_[p-s]*                  → 26
*netmarkets_javascript_[t-z]*                  → 216
*netmarkets_javascript_util_jsfrags_[a-f]*     → 54
*netmarkets_javascript_util_jsfrags_[g-z]*     → 126
*netmarkets_javascript_util_jsfrags_[r-z]*     → 84
*netmarkets_javascript_[v-z]*                  → 12
*netmarkets_javascript_uw*                     → 2
```

### 1.3 `search_code` 的三种用法

| 用法 | query 示例 | 得到什么 |
|---|---|---|
| 字面量找机制 | `jsfrag_combine`、`util/main.js`、`PTC.jca.table` | 本仓引用点 + **依赖 jar 常量池**（`origin=jar`、`line=0`），后者证明平台 Java 内联了哪段前端调用 |
| 限定源码不查 jar | 加 `path_prefix="codebase"` / `"src"` | 只搜客制源码，避开 jar 噪声（注意 `"PTC."` 会命中版权注释 `PTC.`，需换更精确词） |
| 按包名收窄 | `include_prefix` / `exclude_prefix` | 定位特定扩展点实现 |

### 1.4 windchill-cli（`wc`）：在真实服务器上核对与取证

前面都是静态检索。要确认「服务器上目录/文件在不在、内容是什么、部署没部署」，用 `wc`。**本轮未执行任何 `wc` 命令**，下面是**待执行的方法**。

**核对目录与文件（一次一条，不要对 codebase 全盘 findstr/dir /s）**

```bash
wc shell "dir C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript"
wc shell "dir C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript\util"
wc shell "dir C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript\util\jsfrags"
wc shell "dir C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript\util\jsfrags\table"
```

**把文件拉到本地比对**（SFTP 只读，无需 `--yes`；相对路径按 WT_HOME 解析）

```bash
wc download C:\ptc\Windchill_10.2\Windchill\codebase\netmarkets\javascript\util\main.js D:/libs/main.js
wc download codebase/netmarkets/javascript/util/cad.js D:/libs/cad.js
wc download lib/servlet.jar D:/libs/servlet.jar
```

> 用途：`main.js` 是合并产物，下载它可直接验证「某个 `.jsfrag` 有没有被合并进去」及合并顺序——这是排查「我加的片段为什么没生效」最直接的手段。

**反查 class 来源 / 打包 codebase 的 .class**

```bash
wc which ext/app/process/common/IBAUtils.class     # → {resource, locations:[...]}
wc jar -o D:/libs/codebase.jar                     # 服务器端 ant 打全部 **/*.class 并下载
```

**查配置（xconfmanager 封装）**

```bash
wc config get <key>                                 # → {key, value, target_file}
wc config read-file codebase/wt.properties          # 限 1MB；大文件用 wc shell "tail -n 200"
```

**只读查库**（物理只读，拒绝多语句/DML/DDL）

```bash
wc db query "select idA2A2, name from WTDocument where name like '%规范%'" --limit 100
wc db tables "WTDoc*"
```

**日志与就绪判定**

```bash
wc server wait-ready --accept-existing              # 以 MethodServer ready 为准，进程拉起 ≠ 可服务
wc logs tail methodserver --lines 200 --grep "ERROR|Exception"
wc logs download methodserver --tail 2000 --outdir D:/logs
```

**改完部署（`.jsp` / `.jsfrag` / `.js` / `wt.properties`）**

```bash
wc deploy <本地路径...> --target codebase/netmarkets/jsp/... --yes   # JSP/JS 不需编译
wc deploy ./Foo.java --yes && wc build && wc server restart --yes    # Java 走服务器端 ant jc
wc publish <路径...> --yes                                            # 上述编排
```

**安全约束（必须遵守）**

- `--yes` = 「我确认此操作安全」；protected profile 还需 `--force`。被护栏拦截时向用户说明后重试，**不要用 `wc shell` 拼等价命令绕过**。
- DB 通道物理只读；改数据走 `wc api call` / `wc api invoke`（Java API 通道，带缓存/事件/审计）。
- 凭据由用户在对话中提供，用命令行**当次传入**（SSH：`wc --ssh-password <明文> ...`；API：`--as <用户> --password <明文>`）；不读环境变量、不落盘，也不要求用户把密码写进配置文件。
- `wc` 失败默认视为 CLI/环境问题：把 JSON `error` 报给用户后停，不要换参数猜着重试。

**拉取离线帮助中心（WHC）**——帮助正文（如 `wc_en.zip` 里的 HTML）在服务器上位于独立 WHC WebApp 的 `WEB-INF/volume/*.zip`，不在 `codebase/`：

```bash
wc shell "type tomcat\conf\Catalina\localhost\Windchill-WHC.xml"   # 先定位 docBase
wc shell "dir <WHC_ROOT>\WEB-INF\volume & dir <WHC_ROOT>\WEB-INF\toc"
wc download "<WHC_ROOT>\WEB-INF\volume\wc_en.zip" D:/docs/windchill-help/wc_en.zip
```

> 主题 ID 与文件对应：在 `toc/<locale>.xml` 里查 `Topic id="<id>"` 的 `path=`。

### 1.5 其它常规工具

- `search_documents` 查官方帮助文档（`Windchill10.2-官方帮助文档`）、jsdoc（`Windchill10前端js文档`）、项目资料。
- `find_symbol` / `read_file` / `read_brief` 定位实现并在关键处读少量行。
- 怀疑挂点在流程表达式：`find_workflow_refs` / `parse_workflow_xml` / `build_workflow_from_db`。
- 判断「改了不生效」：先 `search_code` 查同名在 `*.xml` / `*.xconf` / `*.properties` 里的出现，再用 `wc` 核对服务器是否已部署、xconf 是否已合并。

## 2. `netmarkets/javascript/` 目录分层

### 2.1 业务域目录（按需加载）

来源：jsdoc 源码页路径编码（**[文档内容]** `symbols/src/*netmarkets_javascript_*`，count=325；下表为**已列举到的域**）。

| 目录 | 样本文件 | 职责（依名与已读内容判断） |
|---|---|---|
| `change2/` | `changeWizard.js`、`changeReports.js` | 变更向导与报表 |
| `changeDirective/`、`hangingChanges/`、`massChange/`、`revise/` | `changeDirective.js`、`deferChange.js`、`massChange.js`、`revise.js` | 更改指令、挂起变更、批量变更、改版 |
| `part/` | `PartHelper.js`、`PartHelper10.1.js`、`PartHelper10.2.js`、`TabularInput.js`、`report/util/PartReportUtil.js` | 部件辅助、表格输入、报表 |
| `product/`、`project/`、`projectmanagement/` | `ProductHelper.js`、`createProductWizard.js`、`projectWizard.js`、`scheduleFieldsValidation.js`、`completeActionValidation.js` | 产品、项目与计划 |
| `wvs/`、`viz/`、`pjlreporting/` | `batchPrintUtils.js`、`clashReportUtils.js`、`queueMonitorMain.js`、`progressMonitor.js`、`viz.js`、`common.js` | 可视化、打印、冲突报告 |
| `lwc/`（17 个） | `layouts.js`、`constraints.js`、`cascadingAttributes.js`、`enumerations.js`、`infopage.js`、`property.js`、`AvailableAttributesPanel.js` | 布局/属性约束（LWC） |
| `dataops/` | `dataops.js`、`objectTypePicker.js`、`queryPicker.js`、`sandbox.js` **+ 多个 `.jsfrag`** | 表单/picker 校验链 |
| `dpimpl/`、`archive/`、`replication/` | `dpimpl.js`、`DPInputValidate.js`、`archive.js`、`editReplicationSchedule.js` | 数据处理、归档、复制 |
| `ato/`（10 个） | `ato.js`、`atoChoiceSelector.js`、`choicerule.js`、`configure-wizard.js`、`options.js` | 配置化选配 |
| `attachments/` | `attachments.js`、`jquery.fileupload.js`、`ptc.jquery.fileupload.js`、`detect_jre.js` | 附件上传（jQuery fileupload 系） |
| `carambola/` | `jsapi.js`、`mvc.js`、`TwoPaneExamples.js`、`storageExamples.js`、`testClients/downloadTest.js`、`ds_DataSourceRegistryStub.js` | **示例/演示区**（名即 Examples/testClients） |
| `classification/`、`effectivity/`、`interop/`、`relcontext/`、`contentControl/`、`picker/`、`reporting/`、`agreements/`、`adhoc/`、`administration/`、`components/`、`annotation/`、`createEPMDocumentCommon/`、`promotionRequest/`、`meeting/`、`wp/`、`uwgmcadx/` | 各域同名脚本 | 各自业务域 |
| `util/` | 见 2.2 | 基础设施（**不是业务域**） |

**加载方式**：这些 `.js` 多数**按需**拉取，不是首屏全量。证据：`symbols/src/..._annotation_annotationFunction.js.html:1` 与 `..._hangingChanges_deferChange.js.html:1` 首行都是

```
PTC.navigation.loadScript('netmarkets/javascript/change2/changeWizard.js');
```

而 `PTC.navigation.loadScript(src, reload)` 的文档说明是「Adds new js files to the page, using ajax call to get t…」；另有 `PTC.trail.loadScript(scriptPath)`「Force reload to ensure the latest version is loaded」。

### 2.2 `util/` 基础设施层（四个东西职责完全不同）

| 条目 | 是什么 | 证据 |
|---|---|---|
| `util/main.js` | **合并产物**，全站引用 | **[平台知识]** `wt.htmlutil.HtmlUtil.createMainFuncs`（`codebase.jar`，条目 `wt/htmlutil/HtmlUtil.class`）内联 `netmarkets/javascript/util/main.js'></script>`；`com.ptc.windchill.enterprise.prefs.server.processors.PreferencesProcessor.writePreferencesJavascript`（`codebase.jar`，条目 `com/ptc/windchill/enterprise/prefs/server/processors/PreferencesProcessor.class`）写 `document.write('<script src="netmarkets/javascript/util/main.js"><\/script>');`；`com.ptc.netmarkets.util.misc.NmAction.jsRedirectWithNoAccessMessage`（`wncWeb.jar`，条目 `com/ptc/netmarkets/util/misc/NmAction.class`）写 `<script type="text/javascript" SRC="javascript/util/main.js"></script>`。**[代码事实]** 客制侧：`[ACME] codebase/netmarkets/jsp/ext/acme/user/ldapPicker.jsp:91`、`[ACME] codebase/netmarkets/jsp/part/createApplicationforNewPart.jsp:201`、`[ACME] src/ext/acme/borrow/templates/CreateBorrowOrder_zh_CN.html:38`、`UpdateBorrowOrder_zh_CN.html:46` |
| `util/jsfrags/` | **片段源码库**（合并源），见第 3 章 | `wc_en/WCCG_UICust_UITechOview_AddCustomCode.html`（Windchill10.2-官方帮助文档） |
| `util/js/managedCollections.js` | `util/js/` 下独立文件 | **[文档内容]** `symbols/src/C__ptc_Windchill_10.2_Windchill_codebase_netmarkets_javascript_util_js_managedCollections.js.html`（仅确认存在） |
| `util/cad.js` | 被客制 JSP 引用 | **[代码事实]** `[ACME] codebase/netmarkets/jsp/ext/acme/user/ldapPicker.jsp:92` 写 `<script src="netmarkets/javascript/util/cad.js">`。**内容未读** |

**`main.js` 有同名多个，别搞混**。jsdoc 源码专门澄清过 **[文档内容]** `symbols/src/..._util_jsfrags_search.jsfrag.html:292-293`：

> This function exists in `com\ptc\core\ca\web\misc\main.js` however the main.js being refered is `javascript\util\main.js`

ACME 的 `ldapPicker.jsp` 同时引了三个 main.js：`:91` `netmarkets/javascript/util/main.js`、`:93` `wtcore/js/com/ptc/core/main.js`。

## 3. `util/jsfrags` 负责什么

### 3.1 定位：PTC 自研前端 JS 的源码形态

- `.jsfrag` = **JavaScript fragment**。官方把两种形态并列：「`<MyScript.js>` or `<MyScriptPart.jsfrag>`」→「JavaScript (whole or fragment)」**[文档内容]** `wc_en/WCCG_UICust_GatherDataUI_FileDownload.html`
- 客制新增片段的部署位置：「To add any custom javascript to all the pages, you should create a new custom jsfrag file. The file needs to be deployed in: `codebase\netmarkets\javascript\util\jsfrags`」，文件可叫 `custom.jsfrag` 或其它未占用名。**[文档内容]** `wc_en/WCCG_UICust_UITechOview_AddCustomCode.html`（Javascript files 段）
- 生效方式（同页原文）：「To include the file in all pages run the combine command. This will make the js available in main.js: `Windchill/bin>ant -f jsfrag_combine.xml`」

### 3.2 内容形态：裸定义（不是类文件、不是 HTML）

例：`symbols/src/..._table_rowUtils.jsfrag.html`（全文 45 行）里就是三个**全局函数**：`getRowItem(row)`（源码第 5 行）、`getRowContext(row, table)`（第 25 行，内部 `row.get('jsca_context')`）、`getRowOid(row)`（第 32 行，内部 `row.get('oid')`）。**[文档内容]**

与 `classes.js` 里那批 `_parent: '-1'` 的扁平全局类互相印证：`rowHandler`、`tableUtils`、`requestHandler`、`requestHandler-selectedItemHelper`、`responseProcessor`、`asyncResponseHandler`、`bundleHandler`、`exportListOperation`、`exportListUtilities`、`searchPicker`、`rowHighlighter`、`treeHandler`、`URL_utils`。**[文档内容]** `classes.js`

### 3.3 三个职责

**(1) 声明命名空间与 Ext 全局值** —— `symbols/src/..._util_jsfrags_util_packages.jsfrag.html`（全文 370 行，读了 1–45）：

- 第 1–11 行：`Ext.namespace("PTC");`、`Ext.BLANK_IMAGE_URL = getBaseHref() + "netmarkets/images/sp.gif";`、IE7/8 下 `Ext.SSL_SECURE_URL`、`Ext.useShims=true`、`Ext.Tip.prototype.maxWidth=420`
- 第 12–26 行 `@changecomment`（**二开硬约束原文**）：functions and classes defined under the PTC package are going forward the correct ones to use / PTC will be the only variable in the global scope / removal of Scriptaculous and the addition of Extjs / **Protoype.js will be removed in the next release, avoid using that library** / **Use PTC supported APIs where possible. Underlying 3rd party libraries may change without notice.**
- 第 27 / 32 / 37 行：`PTC = PTC;`、`PTC.action = {};`、`PTC.jca = {};`

**(2) 按域存放组件实现**（`.jsfrag` 子目录 = `PTC.*` 命名空间真身）：

| 子目录 | 主要文件 | 对应 API |
|---|---|---|
| `table/` | `extTable`、`tableUtils`、`rowHandler`、`miniTable`、`extToolbar`、`extColumnUtils`、`extTableFilters`、`rowUtils`、`findInTable`、`scroll`、`stickiness`、`rowStrikeThrough`、`rowSelectionHandler`、`rowHighlighter`、`registerColumns`、`export`、`dataTableManager`、`jsca`、`WizardGrid`、`RichTextGrid`、`DetailsPopupGrid`、`GridPanelStateful`、`GridFileInputHandler`、`tableResponseHandler`、`focusRowCenter`、`verticalScrollTooltip`、`extSortTable`（各 `.jsfrag`） | `PTC.jca.WTablePanel` / `TableGrid` / `TableFactory` / `PTC.jca.table.Utils` / `rowHandler` |
| `tree/` | `extTree`、`treeHandler`、`treeHandlerJSCA`、`findInTree`、`treeColumnJSRenderer`、`overrides`、`TreePanelStateful` | `PTC.jca.TreeGrid` / `treeHandler` |
| `attribute/` | `attributePanel`、`attributeHelper`、`attrGUICompHelper` + 全套 JSRenderer（`default`、`textBox`、`textArea`、`numeric`、`comboBox`、`enumeratedType`、`radioButton`、`radioButtonGroup`、`boolean`、`link`、`image`、`multi`、`simple`、`spinnerField`、`pushButton`、`textDisplayComponent`、`urlDisplayComponent`、`nmActionRenderer`、`calendar`、`expandCollapsePanels`） | `PTC.attributePanel` / `PTC.attributeHelper` |
| `action/` | `actions`、`FormResult`、`requestHandler`、`asyncResponseHandler`、`dynamicRefresh`、`BatchRequest` | `PTC.action` / `PTC.action.FormResult` / `PTC.actionModel` |
| `wizard/` | `wizard`、`wizard_core`、`saveWizardTable`、`validate`、`validation`、`lightbox`、`wizardIframes`、`driverAttributesSetup` | `PTC.wizard` |
| `infopage/`、`infopage/tab/` | `infoPage`、`infoPageTableMgr`、`miniNavigator`；`tab/TabManager`、`tab/ActiveTab`、`tab/TabSet`、`tab/TabUtils`、`tab/TabContextMenu`、`tab/TabScrollerAddTab`、`tab/myTab`、`tab/myTabStuff` | `PTC.infoPage` / `PTC.infoPage.*` |
| `navigation/` | `navigation`、`navigator`、`breadcrumb`、`uwgmcadx` | `PTC.navigation` / `PTC.navigator` |
| `menu/`、`messaging/`、`state/`、`automation/`、`autosuggest/`、`mpml/` | `menu`；`messaging`、`externalRequest`；`ClientStateProvider`、`ClientStateStore`、`ServerStateProvider`；`automation`、`selenium`、`zzz_trail`、`automation_validation`；`autoSuggest`、`autosuggestToolbar`；`mpmlUtil` | `PTC.menu` / `PTC.messaging` / `PTC.automation` / `PTC.autosuggest` |
| `util/`（**jsfrags 内部的 util，与 `javascript/util/` 不是一层**） | `packages`、`ptc`、`util`、`logging`、`console`、`debug`、`misc`、`browser`、`clipboard`、`oidUtils`、`performance`、`section508`、`theme` | `PTC` / `PTC.util` / `PTC.log` / `PTC.console` / `PTC.debug` |

`jsfrags/` 根层还有一批跨域单文件：`DataSourceRegistry`、`HTMLEncoder`、`SysNavGate`、`WorkflowTaskWindow`、`search`、`searchResults`、`searchButton`、`searchInFolder`、`searchInfo`、`search_performance`、`picker`、`pickerSearch`、`paste`、`partPaste`、`wip`、`lifeCycleDiagram`、`deprecated`、`overrides`、`jslintFailures`、`AdaptersAdmin`、`security`、`signOut`、`splitPane`、`teamUtil`、`templateProcessor`、`typeChooser`、`variantspec`、`viz`、`wvs`、`workflowInfo`、`subscription`、`progressbar`、`objectInitRules`、`objCompare`、`optionmanager`、`effectivity`、`baseline`、`cadx`、`cat`、`changeTemplate`、`chart`、`contextPicker`、`hiddenContextPicker`、`csm`、`domainAdmin`、`dragDrop`、`ec_loadECDynamically`、`fedInfraUI`、`globalSearch`、`homepage`、`listAssignedOptionSet`、`mobileApp`、`partslink`、`parui`、`pendingChanges`、`projectManagement` / `projectStatus` / `projmgmt`、`receivedDelivery`、`reports`、`revisionValidation`、`setConfigurableLinkType`、`structureComponentHandler` / `structureComponentTest`、`atoutils`、`auditing`、`actions/uwgmcadx`。

**(3) 合并进 `main.js` 全站可用** —— 见 3.1 的 `ant -f jsfrag_combine.xml`。

### 3.4 三条装载路径（理解全部目录的关键）

| 路径 | 机制 | 证据 |
|---|---|---|
| **全站合并** | `ant -f jsfrag_combine.xml` → 合并进 `util/main.js` | **[文档内容]** `wc_en/WCCG_UICust_UITechOview_AddCustomCode.html` |
| **按需直引** | JSP/JS 里直接引 `.jsfrag` | **[文档内容]** `symbols/src/..._dataops_contextCriteriaSelection.js.html:1` = `<script type="text/javascript" src="/netmarkets/javascript/util/jsfrags/wizard/saveWizardTable.jsfrag"></script>`；`symbols/src/..._archive_searchCriteriaValidations.js.html:10` = `<%@ include file="/netmarkets/javascript/dataops/beginValidationsOnFinish.jsfrag" %>` |
| **框架装载** | `begin.jspf` 经 `NmPresentationData.getScriptFiles()` 放出 | **[文档内容]** `symbols/src/..._wizard_driverAttributesSetup.jsfrag.html:9` 注释「This file is loaded in begin.jspf via NmPresentationData.getScriptFiles()」 |

**注意**：`.jsfrag` 不只在 `util/jsfrags/` 下——`netmarkets/javascript/dataops/` 里也有（上表第 2 行证据），且该目录 `.js` 与 `.jsfrag` 并存。

### 3.5 框架装载的文件名线索

**[平台知识]** `com.ptc.jca.js`、`com.ptc.jca.cache` 出现在：`com.ptc.netmarkets.util.misc.NmPresentationData.<clinit>`（`wncWeb.jar`，条目 `com/ptc/netmarkets/util/misc/NmPresentationData.class`）、`com.ptc.core.components.tags.core.EnableCorePlatformTag.<clinit>`（`wncWeb.jar`，条目 `com/ptc/core/components/tags/core/EnableCorePlatformTag.class`）、`com.ptc.core.components.util.OidHelperCache.<clinit>`（`wncWeb.jar`，条目 `com/ptc/core/components/util/OidHelperCache.class`）。

## 4. `PTC.*` API 速查（147 个符号页）

`symbols/PTC.*` 共 **147** 条 jsdoc 符号页。每个符号页的 "Defined in" 都指向 3.3 表里的某个 `.jsfrag`。

### 4.1 表格/树（`PTC.jca.*`）——最常用

| 类/命名空间 | 关键成员 | 说明 |
|---|---|---|
| `PTC.jca` | `renderTable(jcaTableConfig)`、`renderMiniTable(...)`、`ActionModelToToolbar(actionModel, table, actionsMenuRequests)`、`ActionModelToMenubar(actionModel, table)`、`ActionModelToComboBox(actionModel)`、`ActionToButton(actionConfig, table, actionsMenuRequests)`、`setGroupingString(tableId, groupingString)`、`setGroupingChangedByClient(tableId)`、`setMultiColumnSortString(tableId, ...)`、`setSortChangedByClient(tableId)`、`sortVersion(store)`、`setIgnoreParentClick(toolBar)`、`reRenderRowsIfVariableRowHeight()`；字段 `ConfirmViewChange`、`PagingBarFunctions`、`setPageTitle` | `renderTable` = 「Renders the EXT table with given table configuration」 |
| `PTC.jca.WTablePanel(jcaTableConfig)` | extends `Ext.Panel`；`addFooterMessage(message, feedbackType)`、`createtoolbarToShortcutbarMultiSelectbarConfig(toolbarConfig, tableId)`、`handleTreeResultLimit(store, records)`、`renderPickerToolbar(gridPanel)` | `jcaTableConfig` 需含 `selectable / rowHeight / minWidth / pageSize / tableName / displayedMessage / selectedMessage / pickView{text,items,defaultActionName} / help / currentColumnModel.gridColumnModel[] / storeFields[] / sortInfo` |
| `PTC.jca.TableGrid(config)` | extends `Ext.ux.grid.LockingGridPanel`；`getToolbar()`、`getToolbarItem(name, type)`、`setHeight(newHeight)`、`onAfterAction(formResult)`；事件 `renderTableStart`、`renderTableEnd`、`datarendered`、`domchange`、`submit`、`beforeComponentRefresh(id, params)`、`beforeRowRefresh` | Grid used for tables |
| `PTC.jca.TableFactory` | `addEvents(grid)`、`createPagingBar(jcaTableConfig, rowStore)` → `PTC.jca.WTablePagingBar`、`getPlugins(jcaTableConfig)`（"The server config which should have a ptype for the different plugin's"） | Defined in `extTable.jsfrag` |
| `PTC.jca.table` | `getWTablePanelID(tableID)`（"For legacy reason, tableID is used for grid"）、`addRowsToFilteredData(rowStore, addRows)`、`addSelectedListener(selModel)`、`updateViewSelectedOnlyItemsCacheValue(tableId, List, isSelected)`、`viewChangeValidate(textField, e)`、`viewSelectedOnlyListener(...)`；字段 `FindStatus`、`SearchField`、`ToolbarLayout`、`log` | — |
| `PTC.jca.table.Utils` | `addRow(table, data)`、`addTreeRow(table, data, parent, hasChildren)`、`addRowStyle(tableid, context, style)`、`addSubmitFormParam(tableId)`、`addTableRefreshParams(table, params)`、`applyColumnLock(gridPanel, sticky)`、`cleanUp(root)`、`reload(id, removeStaleData, ...)`、`isTablePaged(tableId)`、`makeExtPagingLink(config)`、`onObjectsAffected(formResult)`、`parseRowIdentifierWithDoller(context)` | Defined in `tableUtils.jsfrag` |
| `rowHandler`（全局，非 `PTC.` 前缀） | `rowHandler.addRows(oids, tableId, null, {doAjaxUpdate:true})` | `symbols/rowHandler.html`；官方帮助文档 `wc_en/WCCG_UICust_ConstructWizards_WizardProcess.html` 有同款写法 |
| 异步/分块取数 | `PTC.jca.DataSourceRegistry`、`DataSourceProxy`、`DataSourcePagingStore`、`DataSourceTreePagingStore`、`WJsonReader`、`ChunkIterator`、`ChunkReader`、`PTC.jca.dataSource`、`PTC.jca.batch` | 见 4.4 |
| 其它 | `PTC.jca.ColumnUtils`、`PTC.jca.MiniTableSelectedRowStyle`、`PTC.jca.miniTableTitleBar(barConfig)`、`PTC.jca.tree`、`PTC.jca.manager`、`PTC.jca.state`、`PTC.jca.handleFooterButtons`、`PTC.jca.table.findInTable` / `fit` / `scroll` / `stickiness` / `rowStrikeThrough` / `SessionProvider.instance`；`PTC.ux.grid.DetailsPopupGrid` / `RichTextGrid` / `WizardGrid`、`PTC.grid.DragNDropDataGrid` | — |

**表格取数端点在服务端**：**[文档内容]** `symbols/src/..._table_extTable.jsfrag.html` 的 `_createChunkDataTreeStore(jcaTableConfig, colModel)` 里有 `var bparams = jcaTableConfig.storeURL.params;`、`this.proxy.setApi('read', jcaTableConfig.storeURL);` / `this.proxy.url = jcaTableConfig.storeURL.url;`（约 1313–1320 行）——即 **storeURL 由服务端下发**。

### 4.2 向导（`PTC.wizard`）

- 字段：`NEW_ROW_OBJ`（"constant that should be used to create oid strings when adding new rows in a multi object create/edit table"）、`saveTableData`、`StepLinksPanelUtil`、`isReady`
- 方法：`addNewRow(tableId)`、`checkRequired(skipErrorMsg, skipHighlight, stepID)`、`checkClerkRequired(...)`、`checkRequiredRadioButton(...)`、`checkRequiredForRadioButtonGroup(...)`、`close()`、`enableWizardSpecificFields()`、`isEnterKeyPressed()`、`launchCheckinWizard(formResult)`、`limitChars(fieldName, maxByteLength, maxStringLength, e)`、`limitCharsOnKeyPress(...)`、`loadWizard(data)`、`onSaveInCreate(buttonName, submitResultHandler)`、`registerClickHandler(stepLink, stepId)`、`removeSelectHighlight(evt, item)`
- 相关类：`PTC.wizard.StepLinksPanel`、`PTC.wizard.attributePanelLoader`、`PTC.wizardIframes`
- **[平台知识]** 平台侧内联：`com.ptc.core.components.rendering.renderers.TextBoxRenderer.buildJavaScriptActions` / `TextAreaRenderer.buildJavaScriptActions`（`wncWeb.jar`）→ `PTC.wizard.limitCharsOnKeyPress(this.name,`；`com.ptc.core.components.tags.components.WizardTag.writeScripts`（`wncWeb.jar`）→ `PTC.wizard.isReady=false;</script>`；客制侧 `ext.acme.doc.EditProductPartNumRequestDocFormProcessor.doOperation`、`ext.acme.doc.UpdateApplNewNumber.doOperation`、`ext.acme.pms.UpdateProjActFormProcessor.doOperation`（`codebase.jar`）→ `alert("保存成功！");PTC.wizard.close();`

### 4.3 信息页 / 导航 / 属性面板 / 动作 / 工具 / 日志

| 命名空间 | 关键成员 | 用途 |
|---|---|---|
| `PTC`（根） | `onReady(fn, scope, options)`（"Invokes the function when the jca framework is ready to layout objects. This wraps the Ext.onReady and handles some issues with wizard steps such that the tables were not rendering correctly."）、`checkAndFireReady()`、`create(config, defaultType)`、`registerType(xtype, cls)`、`onWindowLoad(fn)`、`onError(e, url, lineNum)`；字段 `theme`、`mainform`、`pageTitleSet`、`selenium`、`changeTemplate`、`atoChoiceSel` | **wizard step 里操作表格优先用 `PTC.onReady`，不要用 `Ext.onReady`** |
| `PTC.util` | `addFormParam(name, params)`、`addFuncWrapper(obj, func)`、`addLoggingWrapper(obj, key)`、`addTimeWrapper(obj, key)`、`cleanAndEval(str)`、`convertStringToFunc(funcString)`、`delayAllCalls(func, delay)`、`deleteComponentWithBackgroundSrc(comp)`、`downloadUrl(url)`、`eventTargetHasSelection(e)`、`getForm(element)`、`getFormAction(mform)`、`getGlobalQuickTipText()`、`getPlugins(domElement, iframeLookupDomElement)`、`getPreference(keyValue)`、`getTextContent(element)`、`getUniqueId()`、`getWeeklyCacheBuster()`、`handlePlugins(dom, reEnable)`；字段 `HTMLEncoder`（防 XSS 编码）、`tableDataManager` | `tableDataManager` 结构 `tableId -> oid -> key -> value`，**用前须 `registerTableListener(tableId)` 注册**；删行不自动处理，需自己调 `remove` |
| `PTC.action` | `addorSetFormValue(key, value, form)`、`addActionWindow(window)`、`fixIconForSSL(item)`、`getActionTarget(name)` / `setActionTarget(name, target)` / `removeActionTarget(name)`、`getMoreInfo(str, token)`、`getPageContext()`、`getWindowSizeFromCookie(windowName)` / `setWindowSizeCookie()`、`openHelpOverview()`；字段 `actionTarget`、`actionWindows`；**事件 `objectsaffected(formResult)`** | 动作目标与窗口管理 |
| `PTC.infoPage` | `goTo(oid, params)`、`onObjectsAffected(formResult)`、`onAfterAction(formResult)`、`handleTabChange(tabPanel, newTab, currentTab)`、`handleComponentRefresh(tabPanel, newTab)`、`refreshTabs(tabPanel, infoModel)`、`displayInfoPage(mainInfoPagePanel)`、`layout(infoModel)`、`addThirdLevelNavTab(actionConfig, tabPanelId, tabId)`、`redirectToTabTable(actionType, actionName, tabPanelId)`、`areGWTTabsPresent()`、`cleanPreviousInfoPageCmps(mainInfoPanelID)`、`defaultActivateTabHandler(actionConfig)`、`isThirdLevelNavHasNoOrOneTable(...)`；字段 `stdTabPanelID`、`stdTlnTabPanelID`、`stdTopTabPanelID`、`mainInfoPageIDSuffix`、`log` | 信息页跳转/刷新 |
| `PTC.navigation` | `loadScript(src, reload)`、`clearCurrentCard()`、`getAccordionPanel()` / `getAccordionItems(mainNavItems)`、`getActiveCard()`、`getCommonPanels()`、`getHeaderPaneUrl()`、`addHistoryToken(url)`、`addOpenRequest(req)`、`evalPageScripts(text)`、`formBaseAjaxRequestChecker(conn, response, options)`、`default_isPageLoaded()`；字段 `contentTabID`、`FORM_BASED_AUTH_FORMID`、`isPageLoaded`、`openRequests` | `loadScript` 是按需加载业务域 JS 的入口 |
| `PTC.attributePanel` | `AttributePanel(panelData)`、`attributeGroup(groupData)`（入参对齐服务端 `com.ptc.core.components.tags.attributePanel.AttributeGroupModel`）、`findParentAttributePanel(childElement)`、`getXTemplate(renderOnTop)`、`getStringLength()`、`resizeGroupWidth(attGroup, resizedWidth)`；**事件 `beforeRender`** | 属性面板渲染 |
| `PTC.log` | `enableLogging(url)`（认 URL 上 `&jsLog=true` 或 `&jsLog=PTC.navigation,PTC.automation`）、`enablePopupAppender()`、`startLogger(inputStr)`（如 `PTC.navigation=DEBUG`） | 底层是 log4javascript 层级 logger；自建可用 `log4javascript.getLogger("PTC.mypackage")` |

**已确认存在但未读正文**的符号页（只列名）：`PTC.automation.*`（8）、`PTC.trail.*`（21）、`PTC.lwc.*`、`PTC.dd.*`、`PTC.menu.*`、`PTC.partslink.*`、`PTC.wvs.*`、`PTC.promotion.PromotionTablePlugin`、`PTC.charting`、`PTC.autosuggest(.SuggestBox)`、`PTC.homepage`、`PTC.miniNavigator`、`PTC.navigator`、`PTC.infoPageTableMgr`、`PTC.exportTable`、`PTC.copyPageAction`、`PTC.reportBuilder`、`PTC.Calendar`、`PTC.mobile`、`PTC.multiValue`、`PTC.lightbox`、`PTC.help`、`PTC.messaging`、`PTC.dynamicRefresh`、`PTC.validation`、`PTC.jsapi`、`PTC.jslint`、`PTC.console`、`PTC.debug`、`PTC.event`、`PTC.actionModel`、`PTC.driverAttributes`、`PTC.performance(.TimeBean)`、`PTC.properties`、`PTC.templateProcessor`、`PTC.csm`、`PTC.ato`、`PTC.pineapple`、`PTC.attributeHelper`、`PTC.attribute.gui.Utils`、`PTC.attributePanel.Utils`、`PTC.attributePanel.attributeGroup.Utils`、`PTC.infoPage.ActiveTab` / `InfoModel` / `TabSet` / `TabUtils` / `myTab`（+`DDLinkProxy`/`DDTableProxy`/`MyTabTOCPanel`）、`PTC.navigation.breadcrumb(.HeaderPanel/.Panel)`、`PTC.wizard.StepLinksPanel` / `attributePanelLoader`。

### 4.4 平台服务端内联的前端调用（jar 常量池旁证）

**[平台知识]** 这些 `PTC.*` 调用由平台 Java 内联生成给浏览器，说明「服务端驱动前端表格」是官方路径：

| 内联字符串 | 出现的类（jar / 条目） |
|---|---|
| `PTC.jca.table.Utils.reload(` | `com.ptc.netmarkets.work.StandardNmWorkItemService.multiunaccept`（`codebase.jar`，`com/ptc/netmarkets/work/StandardNmWorkItemService.class`）；`com.ptc.windchill.option.server.OptionsClientHelper.deleteOptionSet` / `.reviseObject`（`pdmlWeb.jar`，`com/ptc/windchill/option/server/OptionsClientHelper.class`） |
| `PTC.jca.table.Utils.handleViewChange(` | `com.ptc.core.components.rendering.table.DefaultTableRenderer.generateJSONViews`（`wncWeb.jar`，`com/ptc/core/components/rendering/table/DefaultTableRenderer.class`） |
| `PTC.jca.table.saveCurrentView(` | 同上 jar，`…DefaultTableRenderer.appendSaveViewAction` |
| `PTC.jca.table.confirmAdhocView(` | 同上 jar，`…DefaultTableRenderer.appendSaveAsAction` |
| `PTC.jca.table.Utils.deSelectOtherTableRows('',true);` | `com.ptc.core.components.menu.XMenuHelper.getAndAddActionJson`（`wncWeb.jar`，`com/ptc/core/components/menu/XMenuHelper.class`） |
| `PTC.jca.expandNodes` | `com.ptc.jca.json.table.DataSourceTreeRenderer.addDynamicCallback`（`wncWeb.jar`，`com/ptc/jca/json/table/DataSourceTreeRenderer.class`） |
| `window.PTC.util.downloadUrl(` | `ext.acme.optimization.processor.CPCReportProcessor.downloadLoadsheet`（`codebase.jar`，客制）；`com.ptc.core.rule.forms.DownloadCompositeFormProcessor.doOperation`（`codebase.jar`） |
| `javascript:PTC.util._setMainFormStartingElement(tableUtils.findTableID(event));submitFormToNewPJLWindow` | `com.ptc.windchill.cadx.checkout.WFMultiCheckoutURLActionDelegate.URL`（`codebase.jar`） |
| `PTC.util.openWindow(` | `com.ptc.windchill.mpml.datautilities.MpmlLaunchInMRBInfoPageActionDataUtility.getDataValue`（`codebase.jar`） |
| `PTC.util.replaceURL(` | `com.ptc.windchill.option.choicecomponent.tags.RedirectToEditChoiceRuleWizardTag.doTag`（`pdmlWeb.jar`） |

## 5. 本仓实证（ACME）

### 5.1 表格：后端 Builder → JSP include → JS 操作（三段式）

| 环节 | 写法 | 位置 |
|---|---|---|
| 后端定义 | `@ComponentBuilder("ext.acme.acmeReport.mvc.TYPartInfoBuilder")`；`TableConfig table = factory.newTableConfig(); table.setId("ext.acme.acmeReport.mvc.TYPartInfoBuilder")` | `[ACME] src/ext/acme/acmeReport/mvc/TYPartInfoBuilder.java:32` |
| 后端定义（JCA 全能力） | `JcaTableConfig config = (JcaTableConfig)factory.newTableConfig();` + `setConfigurable/setActionModel/setSelectable/setId/setComponentType(ComponentType.TABLE)/setLabel/setShowCount`，列 `JcaColumnConfig` + `setDataUtilityId(...)` | `[ACME] src/ext/acme/baseline/report/mvc/builder/BaseLineQueryReportBuilder.java:90` |
| 同步数据源 | `((JcaTableConfig) tree).setDataSourceMode(DataSourceMode.SYNCHRONOUS);`（防滚动丢数据） | `[ACME] src/ext/acme/bbom/builder/BBOMStructureTableBuilder.java:70` |
| JSP 引入 | `<%@ taglib uri="http://www.ptc.com/windchill/taglib/mvc" prefix="mvc"%>` + `<jsp:include page="${mvc:getComponentURL('ext.acme.doc.builders.DesignVerificationLinkTableBuilder')}"></jsp:include>` | `[ACME] codebase/netmarkets/jsp/ext/acme/doc/editDesignVerificationDocWizStep.jsp:1-3`；同款见 `[ACME] codebase/netmarkets/jsp/acmereport/TYPartInfoSearch.jsp` |
| 取表格组件 | `Ext.getCmp(PTC.jca.table.getWTablePanelID("…Builder")).getGridPanel()` | `[ACME] codebase/netmarkets/jsp/ext/acme/borrow/createBorrowOrder.jsp:92`、`borrow/edit.jsp:40`、`borrow/borrowToProject.jsp:15`、`workflow/technologyDivision.jsp:20`、`doc/editDesignVerificationDocWizStep.jsp:8` |
| 取 store 遍历行 | `PTC.jca.table.Utils.getTable(id).getStore().data.each(...)` | `[ACME] codebase/netmarkets/jsp/ext/acme/borrow/createBorrowOrder.jsp`、`doc/editDesignVerificationDocWizStep.jsp` |
| 加行 / 删行 | `PTC.jca.table.Utils.addRow(table, data)`；`PTC.jca.table.Utils.removeRow(table, oid)`；末了 `table.getView().refresh()` | `[ACME] codebase/netmarkets/jsp/ext/acme/doc/editDesignVerificationDocWizStep.jsp` |
| 带条件重查 | `PTC.jca.table.Utils.reload("ext.acme.acmeReport.mvc.TYPartInfoBuilder", {selected_partNumber:…, refresher:'search'}, true)` | `[ACME] codebase/netmarkets/jsp/acmereport/TYPartInfoSearch.jsp:148`、`acmereport/borrowPartAuditReport.jsp:162` |
| 行内文本框数据保持 | `PTC.util.tableDataManager.registerTableListener("ext.acme.doc.builders.SelectComponentBuilder");` | `[ACME] codebase/netmarkets/jsp/ext/acme/doc/createHyperCompanyDirectoryReportDocWizStep.jsp:31`、`editHyperCompanyDirectoryReportDocWizStep.jsp:31` |
| 保存后回调刷新 | `PTC.action.on('objectsaffected', function(formResult) {…})` | `[ACME] codebase/netmarkets/jsp/ext/acme/doc/createApplDocSetTypeAndAttributesWizStep.jsp:354`、`createDocumentSetTypeAndAttributesWizStep.jsp:357` |
| 前端错误日志 | `PTC.log.error("Error in putBomMassChangeData.js file : ", e);` | `[ACME] codebase/netmarkets/jsp/ext/acme/doc/createHyperCompanyDirectoryReportDocWizStep.jsp:59`、`editHyperCompanyDirectoryReportDocWizStep.jsp:67`、`doc/evaluation/evaluationFeedbackStep.jsp:62`、`mpm/process/taskTime/editTaskTimeStep.jsp:51` |
| Action 挂 infoPage 处理器 | `<command onClick="PTC.infoPage.myTab.renameActionHandler(target, event, table)"/>` | `[ACME] codebase/config/actions/actions.xml:332` |

**结论**：JSP 里**不手搓表格**——后端 `@ComponentBuilder` 出表配置、JSP 用 `mvc:getComponentURL` 引入，前端 JS 只操作已渲染实例。`new PTC.jca.WTablePanel(...)` 在 ACME 与客户BOP 检索 **0 命中**。

### 5.2 ACME 的 `codebase/netmarkets/javascript/` 长什么样

**[代码事实]** 一层只有 4 个目录：`ext/`、`ext5js/`、`part/`、`umeditor/`；无 `util/jsfrags`、无任何 `.jsfrag`（`codebase/netmarkets` 下 `*.jsfrag` 0 命中）。

`ext/` 下分 `app/`、`common/`、`user/`，共 **88 个 `.js`**，实为**第三方库与自制小部件**：

| 文件 | 是什么 |
|---|---|
| `ext/app/ext5js/ext-all.js`、`ext-all-debug.js`、`ext-lang-zh_CN.js` | **ExtJS 5 框架本体**（平台自带是 Ext 3.x/4.x，这批是客制另引版本） |
| `ext/app/ueditor/**` | 百度 UEditor 富文本编辑器全家桶（`ueditor.all.js`、`dialogs/**`、`lang/**`） |
| `ext/app/ueditor/third-party/**` | `jquery-1.10.2.js`、`highcharts/`（含 `modules/`、`themes/`、`adapters/`）、`codemirror/`、`webuploader/`、`zeroclipboard/`、`video-js/`、`SyntaxHighlighter/shCore.js`、`xss.min.js` |
| `ext/app/viewer/viewer.min.js` | 图片/文档查看器 |
| `ext/common/js/loading.js`、`ext/common/portal/{PortalPanel,Portlet,PortalDropZone,PortalColumn}.js`、`ext/common/ux/CellDragDrop.js` | 加载遮罩、Ext 门户组件、单元格拖拽 |
| `ext/user/updateUserWizard.js` | 用户向导 |

**这解释了「为什么看到一堆 ext 开头的 js」**：`ext` 是 PTC 约定的客制/扩展前缀，ACME 往里塞的是**框架与第三方库**，与平台的 `util/jsfrags`（PTC 自研运行时）**不同源**，装载方式也不同（靠 JSP 直接 `<script src>`，如 `[ACME] codebase/netmarkets/jsp/ext/acme/user/ldapPicker.jsp:89-93` 连引 5 个脚本）。

### 5.3 客制全局 JS 的正确挂点

**[文档内容]** `wc_en/WCCG_UICust_UITechOview_AddCustomCode.html` 的 Customization Points 段给出的唯一落点就是 `codebase/netmarkets/jsp/util/begin_custom.jspf`。

**[代码事实]** ACME 恰好有 `[ACME] codebase/netmarkets/jsp/util/begin_custom.jspf`（该目录下唯一文件），内容是三员登录校验 + `Ext.onReady` 改登录名显示——客制全局逻辑走这里，而非往 jsfrags 里塞。

### 5.4 联合项目（客户BOP）

**[代码事实]** 以 `PTC.jca`、`getComponentURL` 在 `project=客户BOP` 检索均 **0 命中**。该项目内**没有** JSP+JCA 表格的既有先例——不是「机制不存在」，而是没有先例文件。

## 6. 已知 / 未知

**已知（有工具证据）**

- `netmarkets/javascript/` 双层结构（业务域目录 + `util/` 基础设施）；`util/main.js` 为 `ant -f jsfrag_combine.xml` 合并 `.jsfrag` 的产物，被平台 Java（`HtmlUtil.createMainFuncs` 等）与客制 JSP 双方引用。
- `util/jsfrags/` 的子目录划分、代表文件、与 `PTC.*` 符号页的配对；`.jsfrag` 的「片段」语义与三条装载路径。
- ACME 的 4 个客制 JS 目录与 88 个 `ext/**/*.js` 的构成；ACME 无 jsfrag；客制全局挂点为 `begin_custom.jspf`。

**未读全（结果带 truncated / hint）**

- `wc_en/WCCG_UICust_UITechOview_AddCustomCode.html` 未含第 40–64 行；`wc_en/WCCG_UICust_GatherDataUI_FileDownload.html` 未含第 43–103 行。
- jsdoc 只读片段：`symbols/PTC.jca.table.Utils.html`（4865 行，读首尾）、`symbols/PTC.jca.WTablePanel.html`（397 行，未含 129–198）、`symbols/PTC.jca.table.html`（3198 行）、`symbols/PTC.jca.html`（4206 行）、`symbols/PTC.util.html`（3134 行）、`symbols/PTC.action.html`（965 行）、`symbols/PTC.wizard.html`（2731 行）、`symbols/PTC.infoPage.html`（2056 行）、`symbols/PTC.navigation.html`（3336 行）、`symbols/src/..._util_jsfrags_util_packages.jsfrag.html`（370 行，读 1–45）。
- `*netmarkets_javascript_*` 共 325 条，第 2.1 节是**已列举到的域**；a–o 段未逐片补全。
- `classes.js` 只读首尾（1–28、182–216），中间 29–181 未读，扁平全局类清单**可能不完整**。

**未取证**

- `jsfrag_combine.xml` 脚本本体、合并后压缩/顺序规则、`main.js` 实际体积。
- `util/cad.js` 内容（仅知被 `ldapPicker.jsp:92` 引用）；`util/js/managedCollections.js` 内容（仅确认存在）。
- `PTC.automation.*` / `PTC.trail.*` / `PTC.lwc.*` / `PTC.dd.*` / `PTC.menu.*` / `PTC.partslink.*` / `PTC.wvs.*` 等仅有符号页名，未读正文。
- 客户BOP 内 `PTC.*` 其它前缀未逐一复检（仅检了 `PTC.jca` 与 `getComponentURL`）。
- **本文件未做任何服务器侧核对**（未执行 `wc`）——第 1.4 章命令是**待执行的方法**，不是已跑通记录。

**已搜关键词**

`jsfrag`、`jsfrag_combine`、`main.js`、`util/main.js`、`netmarkets/javascript`、`loadScript`、`getScriptFiles`、`PTC.`、`PTC.jca`、`PTC.jca.table`、`PTC.wizard`、`PTC.util`、`PTC.infoPage`、`PTC.action`、`PTC.log`、`getWTablePanelID`、`jcaTableConfig`、`WTablePanel`、`new PTC.jca.WTablePanel`、`PTC.jca.DataSourceRegistry`、`jca:table`、`rowHandler.addRows`、`代码入口表`

## 7. 参考条目索引

| 主题 | 主 entry | 次要 entry |
|---|---|---|
| 建 JCA 表格 | `src/ext/acme/baseline/report/mvc/builder/BaseLineQueryReportBuilder.java:90` | `src/ext/acme/acmeReport/mvc/TYPartInfoBuilder.java:32`、`src/ext/acme/bbom/builder/BBOMStructureTableBuilder.java:70` |
| JSP 引入表格 | `codebase/netmarkets/jsp/ext/acme/doc/editDesignVerificationDocWizStep.jsp:1-3` | `codebase/netmarkets/jsp/acmereport/TYPartInfoSearch.jsp` |
| JS 操作表格 | `codebase/netmarkets/jsp/acmereport/TYPartInfoSearch.jsp:148`（reload） | `codebase/netmarkets/jsp/ext/acme/borrow/createBorrowOrder.jsp:92`（getWTablePanelID） |
| 行内数据保持 | `codebase/netmarkets/jsp/ext/acme/doc/createHyperCompanyDirectoryReportDocWizStep.jsp:31` | — |
| 动作后刷新 | `codebase/netmarkets/jsp/ext/acme/doc/createApplDocSetTypeAndAttributesWizStep.jsp:354` | — |
| 客制全局 JS | `codebase/netmarkets/jsp/util/begin_custom.jspf` | `codebase/netmarkets/jsp/ext/acme/user/ldapPicker.jsp:89-93` |
| 平台合并产物 | `netmarkets/javascript/util/main.js` | jar：`wt.htmlutil.HtmlUtil.createMainFuncs`（`codebase.jar`，条目 `wt/htmlutil/HtmlUtil.class`） |
| 片段源码库 | `netmarkets/javascript/util/jsfrags/` | 文档：`wc_en/WCCG_UICust_UITechOview_AddCustomCode.html` |