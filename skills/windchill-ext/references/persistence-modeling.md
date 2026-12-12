# 持久化建模能力（@GenAsPersistable 体系）

注解建模的全景：能建什么、不能建什么、索引怎么写、流程顺序、以及四个实测硬约束。目录布局与注解分层见 [repo-layout.md](repo-layout.md)；注解逐个属性的完整规格见本目录深挖层 [`_modeling-annotations.md`](_modeling-annotations.md)（`_` 前缀 = 非默认加载）。

## 一句话模型

```text
superClass  →  决定「这个对象能干什么」（版本？容器？link？）
interfaces  →  决定「业务语义」（软类型？有效性？可发布？）
注解挂载    →  只决定「怎么存」（表、列、索引、外键）
```

**这套注解就是官方对象的标准建模机制，不是客制专用的旁门左道。** 12.x 的 Javadoc 里，`WTPart` 自己就挂着：

```java
@GenAsPersistable(
   superClass  = RevisionControlled.class,
   interfaces  = { IteratedTranslatable.class, PartVersion.class, ContentHolder.class,
                   EffectivityManageable.class, ViewManageable.class, … })
```

读 OOTB 类的 Javadoc **能直接看到它的注解原文**——这是最可靠的内幕来源，比翻反编译的字节码快得多。

注解属性上那句 `Rose conversion note: Corresponds to Class Specification -> …` 是**从 Rational Rose 迁移到注解时保留的历史对照**，不是"用 Rose 建的"。看到它别当成 OOTB 的构建方式。

**最容易误解的一点：`superClass` 决定存储，LoadFile 决定语义。**

同一个对象，存储和规则分属两条独立的线，混了就会去注解里找根本不存在的东西：

| 你要的 | **存储（表/列）** 由谁给 | **业务语义** 由谁给 |
|--------|----------------------|----------------|
| 版本（修订版 A/B + 迭代 1/2） | 注解 `superClass = RevisionControlled`（+ Master 成对） | 类型系统 + 权限 + 视图/工作区 |
| 生命周期 | 状态及生命周期引用映射 | **Lifecycle LoadFile** 提供模板，OIR 的 `lifeCycle.id` 按类型和上下文给出默认模板 |
| 编号规则 | Master 的 `number` 列 | **OIR LoadFile** |
| 流程 | — | **Workflow LoadFile** |
| 有效性（Effected） | `interfaces` 加 `EffManagedVersion` / `EffectivityManageable` | eff 模块 + 有效性规则 |
| 软类型 | `interfaces` 加 `Typed` | 类型管理器 |
| 可发布 EBOM→MBOM | `interfaces` 加 `Releasable` | 发布模型 |

要验证新建对象的生命周期，先检查继承链提供的生命周期能力，再确认目标上下文存在模板以及合成后的 OIR 选中了它。Java 创建路径需核对调用方实际经过的初始化入口。

## `RevisionControlled` 自动生成的列（注解里一行都不用写）

这是"版本感"从哪来的实证。同一个库里 `superClass = WTObject` 的类只有 6 个自定义列 + 7 个全类通用列，而版本类自动多出这几十列：

| 组 | 列 |
|----|-----|
| **版本三兄弟** | `versionIdA2versionInfo`、`versionLevelA2versionInfo`、`versionSortIdA2versionInfo` |
| **迭代三兄弟** | `branchIditerationInfo`、`iterationIdA2iterationInfo`、`latestiterationInfo` |
| **生命周期状态** | `statestate VARCHAR2(600) NOT NULL` + `idA3A2state` + `classnamekeyA2state` |
| **检出** | `statecheckoutInfo NOT NULL` + `checkoutInfoIsNull` |
| **Master 外键** | `idA3masterReference` + `classnamekeymasterReference` |
| **变更标记** | `hasHangingChange` / `hasPendingChange` / `hasResultingChange` / `hasVariance` |
| 其它 | `idA3domainRef`、`idA3A2lock` + `datelock` + `notelock`、`idA3A2ownership`、`idA3teamId` + `idA3teamTemplateId`、`administrativeLockIsNull`、`idA3A2/B2folderingInfo`、`entrySetadHocAcl`、`eventSet`、`expressionData`、`securityLabels`、`indexersindexerSet` |

⚠️ **`updateCountA2`（迭代号）不是版本列**——`WTObject` 的表里也有。它是所有 `Persistable` 的通用列。想判断"是否最新/哪个大版本"，看 `version*` 三兄弟和 `latestiterationInfo`。

`Master` 侧同理自动多出 `idA3containerReference`（若带 `WTContained`）等列，并**自动建好 `idA3containerReference` 的索引**。

## superClass：能力开关

| superClass | 得到 | 落库形态 |
|-----------|------|---------|
| `Object`（默认）/ `WTObject` | 纯持久化，**无版本** | 自己的表 |
| `Master` | 身份：编号、名称 | 自己的表 |
| `RevisionControlled` | **修订版 + 迭代**（Master/Iteration 成对） | 自己的表 + 自动生成 FK 列 |
| `Iterated` | 有迭代、无修订版 | 自己的表 |
| `ObjectToObjectLink` | 二元关系 | **link 表** |
| `IteratedUsageLink` | 二元关系，**迭代作用域**（roleA 钉父 Iteration；link 行无独立版本历史，见 object-relations R4） | **link 表** |
| `ForeignKeyLink` / `VersionForeignKey` | 关联**不建表**，作为列存在对方表里 | 对方表的列 |
| `IdentificationObject` | 标识对象 | 通常 `@GenAsUnPersistable` |
| `SemanticKey` | 语义键 | 通常 `@GenAsUnPersistable` |

**硬约束**：`superClass` 只能是**一个类**（默认 `Object`）。要建 link **必须用 `@GenAsBinaryLink`**，用 `@GenAsPersistable` 建 link 是错的（官方 javadoc 明写 "if you want to extend a link class, use `GenAsBinaryLink` instead"）。

## 索引能力（重点）

| 能力 | 怎么写 | 生成 DDL |
|------|--------|----------|
| 单列索引 | `@ColumnProperties(index = true)` | `CREATE INDEX <表>$COMPOSI<n> ON (<列>)` |
| 单列唯一 | `@ColumnProperties(unique = true)` | `CREATE UNIQUE INDEX <表>$UN<n> ON (<列>)` |
| 组合索引 | `@TableProperties(compositeIndex1..20 = "…")` | `CREATE INDEX <表>$COMPOSI<n> ON (…)` |
| 组合唯一 | `@TableProperties(compositeUnique1..5 = "…")` | `CREATE UNIQUE INDEX <表>$UNIQUE<n> ON (…)` |
| 表空间 | `tableSpaceName`（表级 `@TableProperties` 或列级 `@ColumnProperties`） | Oracle `TABLESPACE` |
| 表容量 | `oracleTableSize`（**仅 Oracle**） | `STORAGE (INITIAL 20k …)` |

槽位上限：**组合索引 20 个、组合唯一 5 个**。

### 组合索引的继承语义（最容易踩）

`compositeIndex*` / `compositeUnique*` 的默认值是字符串 `"+"`，含义是**继承父类已有表达式再追加**：

| 写法 | 效果 |
|------|------|
| `"+a+b"` | 继承父类的，再加 `a`、`b` |
| `"a+b"`（**无前导 `+`**） | **覆盖**——丢掉继承来的索引 |
| `""` | 删除该组合索引 |
| `"+"`（默认） | 只继承，不加新的 |

官方原话：*"the lack of a leading `+` will override such expressions, effectively deleting inherited indexes (which is rarely desirable)"*。子类想追加必须自己带 `+`。

### 点号表达式 → 列名的翻译（排障必需）

组合索引用的是**查询框架的点号记法**，`+` 连接，生成时才翻成列名。常见对应：

| 表达式片段 | 实际列 |
|-----------|--------|
| `roleAObjectRef.key.id` | `idA3A5` |
| `roleBObjectRef.key.id` | `idA3B5` |
| `typeDefinitionReference.key.id` | `idA2typeDefinitionReference` |
| `typeDefinitionReference.key.branchId` | `branchIdA2typeDefinitionRefe`（被截断，见下） |
| `containerReference.key.id` | `idA3containerReference` |

看 SQL 时必须做这层翻译，否则对不上注解。

### 索引**不支持**的东西

- ❌ 无 `ASC` / `DESC` / 函数索引 / 部分索引 / 过滤索引语法——只有点号表达式 + `+` 拼接
- ❌ `properties` 里**不能放 `Persistable` 类型**（只能 Java 基本类型、`String`、`Timestamp` 或 `ObjectMappable`）；关联 Persistable 只能走 `@GenAsBinaryLink` 或 `@GeneratedForeignKey`

**关于 LOB**：生成结果里**只有 BLOB，没有 CLOB**，且只来自**集合 / 非定长数组**属性（列名带 `blob$` 前缀，如 `blob$entrySetadHocAcl`、`blob$expressionData`），建表脚本里是独立的 `LOB (…) STORE AS (TABLESPACE BLOBS …)` 段。`String` 属性**永远是 `VARCHAR2`**，受下面的 4000 字节封顶约束。

## 四个实测硬约束

来源：某在用项目的 46 张生成表 + 全量生成 DDL（见本仓人工档案，勿把数字当常量）。

1. **`String` 属性列宽封顶 4000 字节。** 实测铁证：注解声明 `upperLimit = 40000`（四万字符）的属性，生成的是 `VARCHAR2(4000)`；该案例全库**无任何** `VARCHAR2` 超过 4000。要存更长只能拆列，或改用**集合/非定长数组**属性（走 BLOB，无此限制）——但那会改变 Java 侧的数据模型，不是无痛替换。
2. **列宽 = 字符上限 × `wt.db.maxBytesPerChar`。** 该仓值为 3，所以 `upperLimit=100` → `VARCHAR2(300)`、`upperLimit=200` → `VARCHAR2(600)`、`upperLimit=1333` → `VARCHAR2(3999)`。取值见 [config-properties.md](config-properties.md)。**封顶在放大之后生效。**
3. **标识符按 30 字节封顶并截断。** `classnamekeycontainerReference` → 实际列名 `classnamekeycontainerReferen`。**列名以生成的 DDL 为准，不要拿注解里的名字猜。**
4. **`persistent = false` 的属性不参与 `EXTERNALIZATION_VERSION_UID` 计算。** 加/删这类字段时 UID 不变、但生成的 `writeExternal` / `readVersionXXX` 会变；若业务类里**保留（override）了** `readVersionXXX`，旧数据反序列化会失败。官方明确说这是预期行为，但保留 override 就必须手工改。

另：`required = true` **不等于** `NOT NULL`——官方说明字段可能属于一个本身非 required 的 `ObjectMappable`。

## 关联建模的三条路

| 路径 | 写法 | 产物 |
|------|------|------|
| 二元 link | `@GenAsBinaryLink(roleA=@GeneratedRole(…), roleB=@GeneratedRole(…))` | 父类是 `ObjectToObjectLink`/`IteratedUsageLink` → **link 表**；父类是 `ForeignKeyLink` → **对方表里的列** |
| 外键 | `@GenAsPersistable(foreignKeys = @GeneratedForeignKey(…))` | **自动生成** `XxxMasterIteration` 类（源码里没有这个文件），作为列存进迭代表 |
| 属性 | `properties` 里放 ObjectMappable | 聚合在**同一张表**的列里 |

关键角色属性：

- `@GeneratedRole`：`name` / `type` / `cardinality`（`DEFAULT`·`ONE`·`ONE_TO_MANY`·`MANY`）/ `owner` / `autoNavigate` / `accessors` / `supportedAPI`
- `@GeneratedForeignKey`：`name`（留空则由两角色名拼成，如 `MasterIteration`）/ `foreignKeyRole`（必填）/ `myRole` / `myRoleIsRoleA` / `superClassName`（默认 `wt.fc.ForeignKeyLink`）
- `@MyRole.cascade`：`true` = 级联删除；`false` = 被引用对象删掉时**引用置 null**（不是报错）

`autoNavigate = true` 会让查询自动带上该角色，省一次数据库命中——`getMaster()` 这类就是靠它。

## Master-Iteration 标准四件套

要「有编号名称、要版本」的对象，案例里 100% 是这四个类成对出现：

| 类 | 建模 |
|----|------|
| `Xxx` | `@GenAsPersistable(superClass = RevisionControlled.class, interfaces = {Typed, WTContained, …})` + `foreignKeys` 指向 Master |
| `XxxMaster` | `@GenAsPersistable(superClass = Master.class)`，带 `number`（常 `unique=true`）与 `name` |
| `XxxMasterIdentity` | `@GenAsUnPersistable(superClass = IdentificationObject.class)`，`XxxMaster.getIdentificationObject()` 返回它 |
| `XxxMasterKey` | `@GenAsPersistable(superClass = SemanticKey.class)` |

`number` 常配 `stringCase = UPPER_CASE` + `changeable = VIA_OTHER_MEANS`（标识不许随便改）。编号/名称加长另见 [attribute-column-extend.md](attribute-column-extend.md)。

## 流程（顺序不能乱）

```text
1. 模型源 <WT_HOME>/src/<pkg>/<Xxx>.java
2. tools class  -Dclass.includes=<pkg>\*        # 编译 + 生成 _Xxx + ClassInfo.ser → codebase
3. tools -Dgen.input=<pkg>.* sql_script         # 生成 create_Xxx_Table.sql / _Index.sql / Make_pkg_*.sql
4. 人工审 SQL（维护窗口）→ 在库执行
5. 合并注册表：tools registry_merge -Dregistry_merge.adds=<dir> -Dregistry_merge.removes=<dir>
6. 编译部署 src + src_gen；重启 MethodServer  
7. 类型管理器里确认新类型（仅当 interfaces 里有 Typed）  
8. 接入 UI：搜索 / 选择器 / 文件夹浏览器注册（**平台通用机制，不只建模需要**——见上一节）
```

**坑**：

- `class` 用 `-Dclass.includes=`（**反斜杠**路径），`sql_script` 用 `-Dgen.input=`（**点号**通配）。参数名不同，别混用。
- `tools.xml` 内置 target 只有 `eclipse_project` / `class` / `bundle` / `sql_script`，各加 `.help` 可看帮助；`registry_merge` 与 `custom_column` 是另外的目标。
- `modelRegistry.properties` / `associationRegistry.properties` **手工维护 + `registry_merge` 合并**，直接覆盖会丢别人的条目。合并前先备份（案例仓的做法：`backupRegistry` 目标写到 `<WT_HOME>/temp/model_registry/backup`）。
- `src_gen` 下生成代码**不可手改**，旧的 preserve 标记机制已废弃。
- 改了 `serialVersionUID` / `persistent` / 序列化相关的注解后，旧数据反序列化是雷区（见上面第 4 条）。

## 持久化对象接入 UI：搜索 / 选择器 / 文件夹浏览器注册

**按组件检查类型注册。** 新的顶层类型可能需要补搜索组件和文件夹浏览器配置。已有原生类型的 SoftType 可能由组件从现有根类型展开，实际行为取决于组件模式、子类型过滤和目标版本。建立文件夹引用、展示类型候选和生成 Solr 索引分别由各自的配置控制。

**`SearchableTypes.properties` 的核心是一张 `COMPONENT_ID → 可搜类型列表` 的映射表**。key 不是随意起的，是**客户端组件 id**：`Foundation.itemPicker` / `Foundation.contextPicker` / `WindchillPDM.allSearch` / `PDMLink.allSearch` 等。理解了这一点，那一堆 key 就都通了。它同时是用户偏好 *My Favorite Types* 的**初始默认值来源**。

| 目标文件 | 注册什么 | 不配的后果 |
|---------|---------|-----------|
| `codebase/com/ptc/windchill/enterprise/search/server/SearchableTypes.properties` | 按组件 id 追加类型：`Foundation.ObjectInitRules`（对象初始化规则选择器）、`WindchillPDM.allSearch`、`Foundation.link`（新建 Link）、`Foundation.itemPicker`（Picker 搜索）、`Foundation.contextPicker` | 搜索 / 选择器里**搜不到** |
| `codebase/com/ptc/core/rule/server/delegate/init/RuleConfigurableTypeAttribute.properties` | `Property name="<类型全名>" default="number,lifeCycle.id,lifeCycle,teamTemplate,folder.id"` | **OIR 可配置哪些属性**由这份白名单决定；不配就只有默认属性 |
| `codebase/wt.properties` | `com.ptc.windchill.enterprise.folder.allFolderBrowser.additionalClasses`（加入文件夹浏览器）、`com.ptc.core.meta.descriptor.server.impl.includeClassStartsWith`（整包纳入元数据扫描） | 不出现在文件夹浏览器；包内类型不被元数据扫描 |
| `codebase/service.properties` | `<Service name="…DataUtility">`、`<Service name="…SimpleValidationFilter">` | DataUtility / Filter 注册不生效 |

三点注意：

1. **这些几乎都是 `AddToProperty`**（多值追加），不是 `Property`（覆盖）。用 `Property` 会把别人的条目冲掉。
2. **`includeClassStartsWith` 填包前缀**（如 `ext.xxx.model`），一次性让整包可见；比逐类列举省事。
3. **`RuleConfigurableTypeAttribute` 不是全局的，是按类型全名逐条配的**——加新类型就得多加一行，漏配就只配得了默认属性。

⚠️ **把类型挂进全量搜索（`PDMLink.allSearch`）是性能负担**，大表类型慎挂。见过现网项目把这一行注释掉、只保留 `Foundation.*` 与 `WindchillPDM.allSearch` 的做法——按实际表规模决定，不要照抄"全都加"。

**用一个总入口 xconf 聚合其余**，避免漏装：

```xml
<!-- 总入口，如 <模块>_dd.xconf -->
<Configuration xmlns:xlink="http://www.w3.org/1999/xlink">
  <ConfigurationRef xlink:href="<模块>_a.xconf"/>
  <ConfigurationRef xlink:href="<模块>_b.xconf"/>
  <Service name="…" targetFile="codebase/service.properties"> … </Service>
</Configuration>
```

注册完记得 `xconfmanager -p`。配置分发通则见 [config-properties.md](config-properties.md)；Picker 侧完整参数见 [picker.md](picker.md)。

## 与 SoftType 的边界

| 需求 | 用什么 |
|------|--------|
| 建**自己的新类型**（自己的类 + 自己的表） | 注解建模 |
| 给**自己的 SoftType** 加业务字段 | IBA（不建列），见 [attributes-iba.md](attributes-iba.md) |
| 给 **OOTB 建模类**（`WTPartMaster` 等）加字段 | 拉模继承新类，或 `custom_column` 加长现有列 |
| 生命周期 / 状态机 / 状态→角色解析 | Lifecycle LoadFile，与注解**无关** |
| 只想在 UI 上加个属性、不想动表 | SoftType + IBA |

## 相关

- 目录布局 / 注解分层 / `src_gen` 禁令：[repo-layout.md](repo-layout.md)
- 加长 Name / Number：[attribute-column-extend.md](attribute-column-extend.md)
- `wt.db.maxBytesPerChar` 与配置分发：[config-properties.md](config-properties.md)
- SoftType / IBA / 生命周期加载：[attributes-iba.md](attributes-iba.md)、[extension-points.md](extension-points.md)
- 建模命令速查：[ops-commands.md](ops-commands.md)
- 库表列名规律：[oid-query.md](oid-query.md)
