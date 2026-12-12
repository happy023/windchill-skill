# Windchill 术语别名与落点

> **深挖层**（`_` 前缀 = 非默认加载）。只解决一件事：**用户说了一个词，把它对上号，然后送去对应专题**。
> 本文**不复述**任何专题的结论。对象/版本/属性/关系/扩展点/配置/库表/前端/命令的具体含义，各专题文件本身已按名词组织，直接读那边。

## 怎么用

1. 先查下面"别名对照"表——中文、英文、缩写都试。
2. 命中 → 读"落点"列的专题。
3. 没命中 → 多半是项目自定义软类型 / 客制类，去类型管理器或当前代码仓反查。

## 一句话定位（四条线别混）

**注解管存 · LoadFile 管语义 · xconf 管注册 · action 管呈现。**
建模、类型系统、运行时配置、界面扩展是四条独立的线，混了就会去错误的地方找答案。详见 [persistence-modeling.md](persistence-modeling.md) 开头的对照。

## 别名对照

| 口语 / 中文 | 平台名（英文 / 缩写 / 类） | 落点 |
|------------|--------------------------|------|
| 部件 / 零件 | Part, `WTPart` / `WTPartMaster` | [common-objects.md](common-objects.md) |
| BOM / 结构 / 用料表 | Usage, `WTPartUsageLink` | [object-relations.md](object-relations.md) |
| 位号 | `componentId`（库表 `VALUEB7`） | [object-relations.md](object-relations.md) |
| 文档 | `WTDocument` | [common-objects.md](common-objects.md) |
| CAD 图档 / 数模 | EPM, `EPMDocument` | [common-objects.md](common-objects.md) |
| 更改请求 / ECR | `WTChangeRequest2` | [common-objects.md](common-objects.md) |
| 更改通告 / 变更单 / ECN | `WTChangeOrder2` | [common-objects.md](common-objects.md) |
| 更改任务 / ECA | `WTChangeActivity2` | [common-objects.md](common-objects.md) |
| 签审包 / 发布单 / 升级请求 | `PromotionNotice` | [common-objects.md](common-objects.md) |
| 基线 | `ManagedBaseline` | [common-objects.md](common-objects.md) |
| 工艺路线 / 工艺计划 / 路线 | `MPMProcessPlan` | [mpm-process-structure.md](mpm-process-structure.md) |
| 工序 / 工步 / 工序卡 | 都是 `MPMOperation`，靠**软类型**区分 | [mpm-process-structure.md](mpm-process-structure.md) |
| 并行工序 / 并行分支 | `MPMSequence`（项目级有或无） | [mpm-process-structure.md](mpm-process-structure.md) |
| 工作中心 / 工厂 / 工装 | `MPMWorkCenter` / `MPMPlant` / `MPMTooling` | [common-objects.md](common-objects.md) |
| 检出 / 检入 / 撤销检出 | CheckOut / CheckIn / UndoCheckout, `WorkInProgressHelper` | [versioning-wip.md](versioning-wip.md) |
| 工作副本 | Working Copy（库表 `wrk`） | [versioning-wip.md](versioning-wip.md) |
| 大版本 / 修订版 / 版次 | Revision（A / B） | [versioning-wip.md](versioning-wip.md) |
| 小版本 / 迭代号 | Iteration（1 / 2） | [versioning-wip.md](versioning-wip.md) |
| 软类型 / 子类型 | SoftType / SubType | [attributes-iba.md](attributes-iba.md) |
| 软属性 / 扩展属性 | IBA | [attributes-iba.md](attributes-iba.md) |
| 编号规则 / 自动编号 | OIR | [extension-points.md](extension-points.md) |
| 状态 / 生命周期 | LifeCycle / `State` | [session-content.md](session-content.md) |
| 流程 / 审批流 | Workflow / Process Template | [workflow-basics.md](workflow-basics.md) |
| 待办 / 我的任务 | WorkItem | [workflow-basics.md](workflow-basics.md) |
| 菜单 / 按钮 / 动作 | Action + ActionModel | [action-models.md](action-models.md) |
| 信息页 / 详情页 | Info Page | [info-page.md](info-page.md) |
| 弹窗选人 / 选零件 | Picker | [picker.md](picker.md) |
| 分步表单 / 向导 | Wizard | [wizard.md](wizard.md) |
| 显示名 / 多语言文案 | RB（Resource Bundle） | [action-models.md](action-models.md) |
| 配置 / 改配置项 | XCONF / `site.xconf` / properties | [config-properties.md](config-properties.md) |
| 方法服务器 / 后台服务 | MethodServer | [ops-commands.md](ops-commands.md) |
| 部署目录 | `codebase` | [ops-commands.md](ops-commands.md) |
| 建表脚本 / 加字段 | DDL / `sql_script` / `custom_column` | [ops-commands.md](ops-commands.md) |
| 对象 ID | OID（`OR:` 串） | [oid-query.md](oid-query.md) |
| 前端脚本 / 页面脚本 | JS / `.jsfrag` / `PTC.*` | [frontend-js.md](frontend-js.md) |

## 包前缀地图（看到类名先反推）

| 前缀 | 属于 | 前缀 | 属于 |
|------|------|------|------|
| `wt.part` | 部件 / BOM | `wt.iba` | 软属性 |
| `wt.doc` | 文档 | `wt.lwc` | 类型系统元数据 |
| `wt.epm` | CAD 文档 | `wt.org` | 用户 / 组织 |
| `wt.change2` | 更改三件套 | `wt.inf` / `wt.folder` | 容器 / 文件夹 |
| `wt.maturity` | 成熟度（签审） | `wt.pom` | 事务 / POM |
| `wt.vc` | 版本 / 检出 | `wt.services` | 服务容器 / 事件 |
| `wt.fc` | 持久化底座 | `wt.pm` / `wt.projmgmt` | 项目 / 模块 |
| `wt.query` | 查询框架 | `com.ptc.windchill.mpml.*` | 工艺（MPM） |
| `com.ptc.netmarkets.*` | Web UI 框架 | `com.ptc.windchill.annotations.metadata` | 建模注解 |

`wt.*` 多为平台核心，`com.ptc.*` 多为平台 UI / 应用；客制常落 `com.ptc.windchill.<vendor>` 或项目自有前缀。**`ext.*` 是项目约定，不是平台通识。**

## 易混对照

| A | B | 一句话 |
|---|---|--------|
| Master | Iteration | 身份 / 内容；编号在 Master，状态和内容在 Iteration |
| 参考 Reference | 说明 Describe | 参考钉 Master；说明钉 Iteration |
| 软类型 + IBA | 注解建模 | 加软属性不建列；建新类型才建表 |
| Lifecycle 状态机 | Workflow 流程 | 前者管状态与转变；后者管任务与办理人 |
| Lifecycle `State` | WorkItem `Status` | 对象状态 / 任务状态 |
| Action | ActionModel | 定义 / 挂载位置；只改 actions 不挂 model 就不显示 |
| Action 显隐 | 信息页 Tab 显隐 | `SimpleValidationFilter` / `UIComponentValidator` |
| FormProcessor | Listener | 主动改 / 被动收事件且能否决 |
| DataUtility | Builder | 一列一属性的显示 / 整张表 |
| xconf | properties | 源 / 产物；改 properties 会被覆盖 |
| `xconfmanager` | `registry_merge` | 运行时配置 / 建模注册表，不通用 |
| OID（`OR:`） | VR 串 | VR 与版本有关，解析出来可能不是最新版 |
| `*Ida2*Info` 列 | `VERSIONIDA2VERSIONINFO` | 前者是子对象 OID；后者才是可读大版本 |
| 覆盖同名 model | 覆盖 OOTB 类 | 前者改 actionModel；后者同包覆盖 `src/com/ptc/**`，高风险 |
| 平台 JS 目录 | 客制 JS 目录 | `javascript\util` 是平台的，`javascript\ext` 才是客制的 |

## 没命中时

1. 软类型内部名：类型管理器里看中文名对应的逻辑键。
2. 客制类：`src/`、`src_gen/` 里反查；`ext.*` 是项目约定。
3. 平台类：IDE 索引 / OpenGrok；关键类的 **Javadoc 直接挂着建模注解原文**，比反编译快。
4. 服务器侧核对：`run_skill(name="windchill-cli")`，先 `wc profile list` 确认环境，不自动写。

---

维护：只加"别名 → 专题"的路由行，不在这里复制专题内容。模块名与是否安装随授权/版本变化，先确认安装清单。