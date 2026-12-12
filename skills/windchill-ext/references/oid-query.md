# OID / 查询 / 持久化导航

平台 API 速查（`wt.fc.*`、`wt.query.*`）。不含任何 `ext.*` 查询封装。

## OID ↔ 对象

```text
OID 字符串  →  ReferenceFactory.getReference(oid)  →  WTReference.getObject()
Persistable →  ReferenceFactory.getReferenceString(...)  →  OID / VR 串
```

- 常见形态：`OR:wt.part.WTPart:12345`（以现场为准）。
- VR / 版本相关串与普通 OR 不同；解析后可能是某一 Iteration，不一定是最新。

## PersistenceHelper

| 能力 | 典型用法 |
|------|----------|
| 查询 | `manager.find(QuerySpec)` → `QueryResult` |
| 按角色找 Link | `manager.find(linkClass, roleA, roleName, roleB)` |
| 单对象导航 | `manager.navigate(obj, role, linkClass, onlyOtherSide)` |
| 持久化 | `save` / `modify` / `delete` / `refresh` |
| 批量侧 | 常配合 `WTArrayList` / `WTHashSet` / `WTKeyedMap` |

`onlyOtherSide`：`false` 常返回 Link；`true` 返回另一端对象（Usage 场景下 RoleB 多为 **Master**）。批量结构导航优先 `StructHelper`（见 [object-relations.md](object-relations.md)）。

## QuerySpec 要点

1. `new QuerySpec()`；需要时 `setAdvancedQueryEnabled(true)`
2. `appendClassList(Xxx.class, true)`
3. `appendWhere(SearchCondition…)`（多条件注意 and/or 追加方式）
4. `PersistenceHelper.manager.find(qs)`
5. 版本对象结果常再过 `LatestConfigSpec`（或视图 ConfigSpec）

按 IBA 过滤：对 `StringValue` 等值表建子查询 / 关联（持有者 id 与定义名/值列），列名以库表为准（字符串值常见 `VALUE2`）。见 [attributes-iba.md](attributes-iba.md)。

只要基类、不要子类型行：`qs.setDescendantQuery(false)`（默认常会连带子类型）。

### 两种 `SearchCondition` 写法（差异）

同一条件有两种常见拼法；**都是** `appendWhere(new SearchCondition(...))`，差别在「左侧写逻辑属性还是库列、右侧要不要包成表达式」。

| | **类 + 属性串**（口语里常叫 SearchCondition 写法） | **`TableColumn` 写法** |
|--|--------------------------------------------------|------------------------|
| 左侧 | `Xxx.class` + 逻辑属性路径（如 `containerReference.key.id`、`Iterated.LATEST_ITERATION`） | `new TableColumn(别名, 库列名)`；别名**从 QuerySpec 取**，勿写死 |
| 右侧 | 直接传 Java 值（`long` / `String` / `State` 等，走对应重载） | 一般包成 `ConstantExpression(值)` |
| 引擎 | 查询框架把逻辑路径翻成列 | **你自己写物理列**；须与下文「库表列」/ 现网表一致 |
| advanced | 简单单表常可不显式开 | 通常要 `qs.setAdvancedQueryEnabled(true)` |
| 适用 | 跟建模属性走、少碰库表 | 高级查询、子查询/多表、已确认列名、与 SQL 对照 |

**`TableColumn` 别名**：`appendClassList` 的返回值是 from 下标，用 `qs.getFromClause().getAliasAt(下标)` 取别名再传入。多表时每个 class 各有别名，**不要假定一定是 `A0`**（单表时常常是，但硬编码易在多表/改顺序后写错）。

```java
QuerySpec qs = new QuerySpec();
qs.setAdvancedQueryEnabled(true);
int idx = qs.appendClassList(WTPartMaster.class, true);
String alias = qs.getFromClause().getAliasAt(idx);

TableColumn tcNumber = new TableColumn(alias, "WTPARTNUMBER");
TableColumn tcName = new TableColumn(alias, "NAME");
TableColumn tcContainer = new TableColumn(alias, "IDA3CONTAINERREFERENCE");
// … appendWhere(new SearchCondition(tcContainer, EQUAL, new ConstantExpression(...)), new int[]{idx});
```

同一「按容器过滤」对照（示意；完整签名以现场 API 为准）：

```java
// 类 + 属性串
qs.appendWhere(new SearchCondition(
    MPMProcessPlan.class,
    WTContained.CONTAINER_REFERENCE + ".key.id",
    SearchCondition.EQUAL,
    containerId), new int[]{0});

// TableColumn（两参：别名 + 列名；无单参列名构造）
qs.setAdvancedQueryEnabled(true);
int idx = qs.appendClassList(MPMProcessPlan.class, true);
String alias = qs.getFromClause().getAliasAt(idx);
qs.appendWhere(new SearchCondition(
    new TableColumn(alias, "IDA3CONTAINERREFERENCE"),
    SearchCondition.EQUAL,
    new ConstantExpression(containerId)), new int[]{idx});
```

- 二者语义可等价，**不要混用同一套名字**：属性串 ≠ 库列名（`containerReference.key.id` ↔ `IDA3CONTAINERREFERENCE`）。对照见 [persistence-modeling.md](persistence-modeling.md) 点号表与下文「库表列」；现网可用 `wc type show` / `wc db` 核列。
- 左侧也可用 `ClassAttribute(类, 属性串)` 再塞进 `SearchCondition`，仍属「逻辑属性」一侧，与 `TableColumn` 相对。
- `TableColumn` / `ConstantExpression` 的重载细节查 API，skill 只钉住上述差异与易错点。

## 集合类型

批量 API 入参/出参多用 `WTCollection` 体系：`WTArrayList`、`WTKeyedMap`（key 常为 `ObjectReference`）。遍历 `WTKeyedMap` 时用 `WTEntry`，value 常为 `WTList`。

## 库表列（一般规律）

| 模式 | 含义 |
|------|------|
| `IDA2A2` | 本行对象 id |
| `IDA3A*` / `CLASSNAMEKEYA*` | 指向 roleA（或关联端）的 id / 类名键，成对出现；`CLASSNAMEKEY*` 存的是**类名字符串** |
| `IDA3B*` / `CLASSNAMEKEYB*` | 指向 roleB 一端 |
| `IDA3MASTERREFERENCE` | Iteration → Master |
| 字符串 IBA 值 | 常见看 `VALUE2`（及定义表 `StringDefinition`）；勿默认只用 `VALUE` |

版本对象（工序/工步/零件等）通用列：

| 列 | 含义 |
|----|------|
| `IDA3MASTERREFERENCE` | 对应 Master 的 `IDA2A2` |
| `VERSIONIDA2VERSIONINFO` / `UPDATECOUNTA2` | 大版本（如 `A`）/ 小版本（如 `2`） |
| `LATESTITERATIONINFO` | `1` = 最新迭代（是**每个大版本**内最新，不是整条 Master 一行）；跨修订取最大要自连接 `VERSIONSORTIDA2VERSIONINFO` |
| `STATESTATE` | 生命周期状态（`INWORK` / `RELEASED` …） |
| `STATECHECKOUTINFO` | `wrk` 工作副本 / `c-o` 他人检出 / `c/i` 检入 |
| `IDA3VIEW` / `IDA3CONTAINERREFERENCE` | 视图 / 所在容器（`PDMLinkProduct`）的 `IDA2A2` |
| `CREATESTAMPA2` / `UPDATESTAMPA2` | 创建 / 更新时间 |

**别把 `*Ida2*Info` 当版本号读**：`VersionIda2VersionInfo` / `IterationIda2IterationInfo` 是指向 `VersionInfo` / `IterationInfo` 子对象的 **OID**，读到的是一串 ID；可读的 `A` / `1` 在 `VERSIONIDA2VERSIONINFO` / `UPDATECOUNTA2`。（培训课件把它写成"大版本/小版本"，是错的。来源: 数据库表介绍.ppt p3）

「最新」三层与检出状态的坑见 [versioning-wip.md](versioning-wip.md)。

`CLIENTTAB` 存客制化菜单条目；首页菜单打不开 / 菜单异常时可查此表。

### 关系表：EPM 与部件

部件 ↔ CAD 文档（提供内容 / 所有者 / 图像 / 提供图像）落在 `EPMBuildRule` / `EPMBuildHistory`，两端列是 **`BRANCHIDA3A5` / `BRANCHIDA3B5`**（对应两端对象的 `BRANCHIDITERATIONINFO`），**不是** `IDA3A5` / `IDA3B5` 的 OID；关系类别看 `BUILDTYPE`。`EPMReferenceLink` / `EPMMemberLink` / `EPMVariantLink` 才是常规 OID 两端（EPM 内部关系）。来源: 数据库表介绍.ppt p24

### 关系表：BOM 行属性

`WTPartUsageLink` 上的业务列：`VALUEB7` 位号、`AMOUNTA7` 数量、`UNITA7` 单位、`LINEORDERNUMBER` 行号（同一 Link 同一父子可有多种字段族带数字后缀）。来源: 数据库表介绍.ppt p16

### 类型 / CAD 工具落点

- 业务对象软类型：取该对象 `IDA2TYPEDEFINITIONREFERENCE` → `WTTypeDefinition.IDA2A2`；类型层级在 `WTTypeDefinitionMaster.INTHID`。来源: 数据库表介绍.ppt p26
- 这份 CAD 是用什么工具建的：`EPMDocumentMaster.AUTHORINGAPPLICATION`（PROE / CATIAV5 …），同表 `CADNAME` 是 CAD 名称。CAD 解析类问题先看这两列。来源: 数据库表介绍.ppt p7

更长的表名字典、软属性表结构与 LWC 元数据见本目录深挖层 [`_datatable-notes.md`](_datatable-notes.md)（`_` 前缀 = 非默认加载）；业务对象 → 表 → 列的成对清单（部件 / 文档 / EPM / 变更 / Link / 类型 / 属性）见 [`_business-object-tables.md`](_business-object-tables.md)。
