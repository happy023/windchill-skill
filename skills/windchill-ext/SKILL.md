---
name: windchill-ext
description: >-
  Windchill 开发、扩展、平台问题解答：先加载本 skill。
  含二开选型、扩展点、平台机制/架构解释（如索引·Solr、生命周期、权限）、
  在哪改/谁调用/影响面/排障、改了不生效等知识向问题。
  结论要依赖服务器是否已部署/已注册/配置是否生效时，同时加载 windchill-cli。
  不含客户包名与 ext.* 封装。
complements: [windchill-cli]
---

# Windchill 二开（平台知识索引）

本 skill 告诉 Agent：**有哪些 Windchill 二开知识、问题通常落在哪类扩展点**。
具体包名、`@Path` 以当前代码仓反查为准；**勿把 `ext.*` 工具类当通用知识源**。

`references/` 分两层：**决策层**（无前缀，进下方索引，日常走这里）与**深挖层**（`_` 前缀，非默认加载，仅在决策层指向时读）。本目录之外的一切（仓库 `materials/` 的项目档案、运维截图）**不属于本 skill，不要去找**。

领域红线（非分析剧本）：

- 仓库有实现 ≠ 服务器已部署 / 已注册 / xconf 已合并；需核对运行时时同时 `run_skill(name="windchill-cli")`。
- 用 `wc` 核对现网时：**SSH/DB 连通失败即停**（虚拟机常未开），禁止多端口探测或换通道连撞；见 windchill-cli「连通失败即停」。
- 平台通识可用；配置合法值 / API 常量须有本轮依据，不得凭记忆写成已验证。
- 搜 Windchill 官方/平台文档时：语料多为英文术语与类名。中文关键词常 0 命中或偏题；优先用英文产品词、包名、类名（如 `Index Search`、`IndexingQueue`、`Solr`），中文只作辅搜或对已命中正文做理解，勿把「中文搜空」当成没有文档。

人工素材（项目档案、运维截图、杂记）留在本仓 `materials/`，**不安装进本 skill**；Agent 只依赖本目录 `references/`。

## 平台参考

### 扩展与落地

- [extension-points.md](references/extension-points.md)
- [repo-layout.md](references/repo-layout.md)
- [persistence-modeling.md](references/persistence-modeling.md)
- [action-models.md](references/action-models.md)
- [ui-components.md](references/ui-components.md) — DataUtility / Builder；DataSourceMode 三模式与执行顺序
- [frontend-js.md](references/frontend-js.md)
- [deploy-activation.md](references/deploy-activation.md)
- [ootb-override.md](references/ootb-override.md)
- [ops-commands.md](references/ops-commands.md)
- [config-properties.md](references/config-properties.md)
- [change-unit.md](references/change-unit.md)
- [debug-urls.md](references/debug-urls.md)
- [index-search-solr.md](references/index-search-solr.md)
- [persistence-cache.md](references/persistence-cache.md)
- [ldap-auth.md](references/ldap-auth.md)

### 对象与 API

- [java-coding-constraints.md](references/java-coding-constraints.md) — 写 Java 前必读：StringUtils、getNumber/getName、Link、视图 ConfigSpec 回退、禁静默兜底、contains、查询勿 N+1
- [common-objects.md](references/common-objects.md)
- [object-relations.md](references/object-relations.md)
- [mpm-process-structure.md](references/mpm-process-structure.md)
- [versioning-wip.md](references/versioning-wip.md)
- [event-listeners.md](references/event-listeners.md)
- [attributes-iba.md](references/attributes-iba.md)
- [attribute-column-extend.md](references/attribute-column-extend.md)
- [oid-query.md](references/oid-query.md) — OID / QuerySpec；SearchCondition 两种写法（属性串 vs TableColumn）
- [session-content.md](references/session-content.md)
- [workflow-basics.md](references/workflow-basics.md) — ProcessData、机器人回写盖写、expr 源/缓存、按路由意见、关联流程含子流程、NmLoader
- [pdf-printing.md](references/pdf-printing.md) — AcroForm 一行域一行字、/Q、CJK 脏字符

### 页面与控件

- [info-page.md](references/info-page.md)
- [wizard.md](references/wizard.md)
- [picker.md](references/picker.md)

## 需求 → 扩展点

| 需求 | 首选 | 注册 / 落点 | 生效 |
|------|------|-------------|------|
| 菜单 / 工具栏 | Action + ActionModel | `*-actions.xml` + `*-actionModels.xml` + RB | 拷贝 codebase；`Reload Action(s)` 可免重启 |
| 按钮显隐 | SimpleValidationFilter | Action `includeFilter` + xconf | ant xconf |
| 信息页 Tab / 整页 | Info Builder（`@TypeBased`） | 三段 actionModel + `ComponentId.INFOPAGE_ID` | 重启 MethodServer |
| 信息页 Tab / 内容显隐 | UIComponentValidator | model `includeFilter` 或按 action 名 xconf | ant xconf + 重启 |
| 向导 Wizard | `<jca:wizard>` + FormProcessor | actions `command class/method` + `beginWizard.jspf` | 编译部署 |
| 选择器 Picker | `wctags:*` / `p:typePicker` | `pickerAttributes.xml` + `pickerCallback` | JSP/JS 直接部署 |
| 表格 / 树 | ComponentBuilder | `MVCDispatcher-servlet.xml` import + mvc 配置 scan 或 bean | 重启 |
| PSB 属性页挂自定义表格 | `jca:` 声明式表格 JSP + `site.xconf` 挂载（不写 Builder） | `codebase/netmarkets/jsp/<dir>/x.jsp` + `displayCustomJSPInAttributesTab` | 拷贝 codebase；`xconfmanager -Fp` + 重启；需 PDMLink 11.2+ |
| 查询条件区 | wrapper tag + populator tag | `WEB-INF/tlds` + JSP | JSP 直接部署 |
| 前端 JS / jsfrag / `PTC.*` | JSP + `PTC.*` | `jsp/util/begin_custom.jspf`（全局）或 `javascript/util/jsfrags` + `ant -f jsfrag_combine.xml` | JSP/JS 直接部署；jsfrag 需重跑 combine |
| 列渲染 / 可编辑 | DataUtility | xconf selector + 列绑定或布局属性 | ant xconf |
| 对象事件联动 / 否决链 | Listener（含平台 jar 内挂接） | 见 [event-listeners.md](references/event-listeners.md)；客制常见 xconf `wt.services.service.*` | ant xconf + 重启（平台服务另计） |
| 异步处理 | ProcessingQueue | 代码入队 + 服务器建队列 | 编译；确认队列启用 |
| SoftType / IBA / OIR / LC | LoadFile | loadFiles types / rule / lifecycle | 服务器导入 |
| 流程机器人 / 校验 / 按路由意见 | WF Expression → Java | 流程 XML + Helper；意见见 workflow-basics | 编译 + 模板同步 |
| PDF 表单域打印 / CJK 空白 | AcroForm + iText | 模板 `/Q` + 折行按域宽；见 pdf-printing | 模板/数据/代码按症状 |
| 自建持久化对象 | `@GenAsPersistable` | model + src_gen + registry + DDL | 建模流程（tools class → sql_script → registry_merge） |
| 加索引 / 组合唯一 | `@ColumnProperties(index/unique)`、`@TableProperties(compositeIndex1..20 / compositeUnique1..5)` | 点号表达式，注意继承语义（前导 `+`） | 重新 `sql_script` + 改库 |
| 页面 / 内部 API | Spring `@Controller` | mvc 配置 | 重启 |
| 对外 REST | JAX-RS `@Path` | xconf → rest.properties | ant xconf + 重启 |
| OOTB 行为修改 | 同包覆盖或 ActionModel 覆盖 | `src/com/ptc/**` 或 custom actionModels | 高风险；慎用 |
| 改平台配置项（`wt.properties` 等） | `site.xconf` + `xconfmanager`（**禁直接编辑 properties**） | 单条 `xconfmanager --add -t -p`；批量写自有 xconf 再 `-i` | `xconfmanager -p`（必要时 `-F`）+ 重启 |

## 入口反查口诀

```text
按钮问题     → actions / actionModels → Filter → Processor
菜单出来了没字 → action.properties 缺 key；Tab 走 RB 的 object.<model>.description
              （见 action-models「显示名走哪条路」）
WC12菜单NPE   → action-models：长列表勿硬塞 custom-actionModels.xml；改 customActionModels 属性
表格列问题   → Builder → DataUtility（xconf + 挂载点：列 or 布局属性）
表格一次拉全量 → ui-components：DataSourceMode.SYNCHRONOUS（DISABLED≠空表）
表格慢/格重复查 → ui-components：config→data→行×列 DU；Builder 局部变量不进 DU
表格取不到数 → frontend-js 表格渲染事件（dataSourceComplete / renderTableEnd）
信息页问题   → info-page.md：Tab 用 submodel 还是 action；SoftType 有无自己的 @TypeBased Builder
藏信息页属性/列 → info-page「临时隐藏」：面板 CSS；表格 Ext setHidden（勿 CSS 藏列）
属性区空白   → info-page.md Layout 与 Screen Type（新 SoftType 须建 Default Layout）
向导问题     → wizard.md：beginWizard.jspf / preloadWizardPage / null___name___textbox
选择器问题   → picker.md：pickerAttributes.xml / 两种 callback 签名
表格前端操作 → frontend-js（JSP 引入 + PTC.jca，勿在 JSP 手搓 WTablePanel）
保存 / UI 落库 → FormProcessor / Controller → Helper；若问平台能否改/被拦
               → 见 event-listeners（dispatchVetoableEvent 等，勿停在方法体）
检出/检入/撤销/删除/改不动 → 先 event-listeners 姿态，再 versioning-wip API
状态自己变了 → Workflow 表达式 → Java；WorkItem 见 workflow-basics
流程变量写了没生效 → workflow-basics：机器人结束回写盖 setValue；成功分支赋字段
表达式源/清缓存 → workflow-basics：权威在库 exprBody；codebase/.../expr 是编译缓存
按路由必填意见 → workflow-basics：挂该路由 Transition + getTaskComments()
关联流程拿错主/子 → workflow-basics：getAssociatedProcesses 含子流程；按模板名过滤再取最新
UsageLink 下标/Master → object-relations：getUses [0]=Link [1]=子；[1] 可能是 Master 则跳过勿 resolve
内容 500/NPE  → session-content：getContents(null) 禁；先判空 holder
PDF 空白/CJK  → pdf-printing：脏字符 getWidth 越界；表单域一行一域 + /Q
编号 / 默认目录 → OIR / Rule LoadFile
改了不生效   → debug-urls.md 先取证（Action Report 按 Definition File 搜 /
              Action Model Report 的 Overridden By + Definition File /
              Property Report 看该属性已挂了什么）
              → 再查 overwrite、xconf 未合并、未重启、LoadFile 未导入
起不来/慢   → ops-commands（堆设置、MethodServer ready 分段、Tomcat jarsToSkip）
集群重启后类型/属性变英文 → ops-commands：须全节点停干净再启
类在哪个jar → ops-commands（平台 jar 位置地图；wc which / wc jar）
DataUtility名对哪个类 → wc datautility <selector>（windchill-cli；解析 service.properties，
              --which 查类加载位置 / --source 找注册 xconf / --service 查 Filter 等）
版本概念     → versioning-wip（最新三层 + Link 对称）；Link → object-relations
最新却拿到旧版 → versioning-wip：勿在最新 QuerySpec 里先滤 STATECHECKOUTINFO=c/i；取出后再滤
写 Java 约束 → java-coding-constraints（StringUtils；getter 非 null；禁静默兜底；
              contains；查询勿 N+1；Link / ConfigSpec 回退；泛型 / foreach）
工艺树层级  → mpm-process-structure（定点查层，勿默认递归；资源浅层；Ext 树 id）
属性读写     → attributes-iba（Timestamp 斜杠；静默跳过）；加长 → attribute-column-extend
建模注解     → persistence-modeling；目录 → repo-layout；名称编号加长 → attribute-column-extend
OID/查询     → oid-query；命令 → ops-commands；配置项改哪/为何不生效 → config-properties
Keyword搜不到 → index-search-solr（规则→队列→Builder→Solr→ACL；无 DB 回退）
完整编号Keyword空、属性能查到 → index-search-solr：stopwords 单字母切段；改词表后重建索引
NEW_VERSION误当修订 → event-listeners：检出也派发；先判检出/工作副本
流程专用队列 → workflow-basics：dedicatedQueueMode；显式入队>模板专用>默认
IBA存不下长串 → attributes-iba：StringValue 列 UpperLimit + VALUE/VALUE2 都改；约束是另一层
带条件表格分页乱 → ui-components：条件进 session，分页从 session 取，进出页清理
写了页面旧/想直写库 → persistence-cache（分域缓存 + 禁直写五条）
登录/查不到人/disconnected → ldap-auth（认证 ≠ JNDI ≠ WTUser）
队列不跑/查错日志 → ops-commands「运行时角色」（SM/MS/BG/队列节点）
变更凑文件   → change-unit；生效步骤 → deploy-activation
名词不认识   → _glossary.md（别名/缩写/包前缀 → 落点）
```

## 落地衔接

选扩展点后：在**当前仓库**找仍被引用的参考实现 → 按 [change-unit.md](references/change-unit.md) 凑齐文件 → 按 [deploy-activation.md](references/deploy-activation.md) 生效。只把对 `wt.*` / `com.ptc.*` 的调用沉淀为本 skill，不把 `ext.*` 当标准库写入。
