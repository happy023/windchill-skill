# 软属性 / 类型元数据

平台 API 速查（`PersistableAdapter`、IBA、类型定义）。不含任何 `ext.*` 封装。

## SoftType / IBA vs `@GenAsPersistable`

| | SoftType / IBA | `@GenAsPersistable` |
|--|----------------|---------------------|
| 手段 | 类型管理器 / LoadFile | 模型源 → 拉模 → SQL |
| 存储 | 类型系统 + IBA 值表 | 独立表 / POM |
| 生效 | 导入类型 / 现场配置 | ClassInfo + DB + 重启 |

全局属性定义缺失时，部分更新路径可能**静默跳过**（无异常、事务仍成功）。以 `StringDefinition`（及对应 Definition 表）为准，勿信「文档写现网已有」。

排查（有迭代 `IDA2A2`）：先查该迭代 `StringValue` 已有哪些名；再查 `StringDefinition` 缺不缺该内部名；对照代码常量与 Definition.NAME 一字不差。编号/名称多在 **Master** 表，勿在迭代表猜 `*NUMBER`。

### `VALUE` vs `VALUE2`（字符串 IBA）

| 列 | 常见语义 | 查询注意 |
|----|----------|----------|
| `VALUE` | 常为大写/规范化值；部分库有函数索引（如 `PREFIX(VALUE)`） | 适合走索引的等值/前缀过滤 |
| `VALUE2` | **原始值**（保留大小写）；未必有索引 | 读写业务值、排障「界面有库里空」优先看它 |

- 只查 `VALUE` 可能漏掉大小写敏感或超长场景；**精确匹配**时常需 `VALUE` 与 `VALUE2` 条件对齐（尤其值可能 **>200** 字符时）。
- 过滤尽量带 `CLASSNAMEKEYA4`（holder 类名）+ `IDA3A6`→`StringDefinition.NAME`，见下节。

## Timestamp

- Timestamp 型 IBA 勿用只查 `StringDefinition` 的「取字符串」去读（会空）；用 `PersistableAdapter` 或按类型取值（注意时区/日历日）。
- 自研写入工具若按某 locale 的 `SimpleDateFormat` 解析，格式以**该工具源码**为准——**不是** OOTB 统一行为。
- 常见坑（zh_CN）：写入侧期望 **`yyyy/MM/dd[ HH:mm:ss]`（斜杠）**，业务传 `yyyy-MM-dd`（横杠）可能 `ParseException`。在**调用点**适配，勿轻易改公共默认格式。

## 枚举

- UI/与类型管理器排序一致：`TypeDefinitionServiceHelper.service.getEnumDefView(enumName)` → `getEnumeratedSet(locale)` + `LWCEnumerationEntryValuesFactory` 取 display。
- 库表侧常见 `LWCEnumerationEntry` / `LWCEnumerationEntryLink` / `LWCPropertyValue`（排序等）；现场列名以元数据为准。

## 软属性库表结构（写 SQL / 查库前先看）

| 表 | 含义 |
|----|------|
| `StringDefinition` / `FloatDefinition` / `IntegerDefinition` / `BooleanDefinition` / `TimestampDefinition` | 按值类型**分表**的属性定义；列相同：`IDA2A2` `NAME`（内部名，逻辑键）`DESCRIPTION` `DISPLAYNAME`（显示名，**不可当逻辑键**） |
| `StringValue` / `FloatValue` / `IntegerValue` / `BooleanValue` / `TimestampValue` | 属性值；`IDA2A2` `VALUE`（字符串另有 `VALUE2`）`IDA3A4`（holder）`IDA3A6`（Definition）`CLASSNAMEKEYA4`（holder 类名） |

**关键一列 `CLASSNAMEKEYA4`** = holder 对象的**类名**（如 `wt.part.WTPart`，非软类型）。按 IBA 过滤时加上它，可避免把别的持有者类型上的同名属性值 join 进来——漏掉就是脏结果或错行数。

`LWCTypeDefinition` 侧：软属性挂 `LWCTypeDefinition`，软类型挂 `WTTypeDefinition`；全局属性定义 `LWCIBAAttDefinition` 经 `IDA3A5`（所属类型）/ `IDA3B5` + `IDA3A7` + `CLASSNAMEKEYA7`（如 `wt.iba.definition.StringDefinition`）指向具体定义类型。  
值类型可由 `LWCDatatypeDefinition.HANDLERCLASSNAME` 反查（`*DatatypeHandler` → 对应 Java 值类型，如 `StringDatatypeHandler`→`java.lang.String`、`RichTextDataTypeHandler`→`com.ptc.core.richtext.HTMLText`）。

表名/列名随版本与现场定制有差异，**以现网元数据为准**；长表字典见本目录深挖层 [`_datatable-notes.md`](_datatable-notes.md)。

## 按 IBA 查库（性能）

- 先查出各 `StringDefinition.IDA2A2`，再关联 `StringValue`，避免大表反复按 `NAME` join。
- 部分库在 `VALUE` 上有函数索引（如 `PREFIX(VALUE)`），`VALUE2` 未必有索引；过滤条件尽量走有索引的列/写法。
- 多 IBA 条件常用子查询 / `UNION` 收敛到持有者 `IDA2A2`，再套部件最新/视图等条件。

## PersistableAdapter（推荐读写）

| 操作 | OperationIdentifier | 要点 |
|------|---------------------|------|
| 读 | `DisplayOperationIdentifier` | `load(名…)` → `get` |
| 写 | `UpdateOperationIdentifier` | `load` → `set` → `apply()` → 通常再 `PersistenceHelper.manager.modify` |

构造：`new PersistableAdapter(holder, typeName或null, locale, operationId)`。  
`typeName` 为 null 时常自动推断。

值类型常见：`String`、`Boolean`、`FloatingPoint`、`FloatingPointWithUnits`、`Timestamp`；多值可为数组。

## 批量属性（BusinessObject）

大批量读写优先 `BusinessObjectHelper` / `BusinessObjectHelperFactory`（按类型 + locale 建 `BusinessObject` 列表再取/设字段），避免逐对象 Adapter 循环。

## 旧式 IBA 容器

`IBAValueHelper.service.refreshAttributeContainer` + `DefaultAttributeContainer` / litevalue：适合部分检入态或拷贝属性场景；新代码优先 Adapter。

## 类型标识

| API | 用途 |
|-----|------|
| `TypeIdentifierHelper.getType(obj)` | `getTypename()` / `getTypeInternalName()` |
| `TypeDefinitionServiceHelper.service.getTypeDefView(ti)` | 类型定义读视图（约束、枚举、布局元数据） |
| `AttributeTypeSummary` / 约束视图 | 必填、枚举、长度等 |

布局里 Data Utility / 组件 id 常带 `IBA|` 前缀，与内部名比对时需剥离（见 [ui-components.md](ui-components.md)）。

## 与扩展点的关系

类型、IBA、OIR、生命周期模板以 **LoadFile / 类型管理器** 为源；仓库有文件 ≠ 现网已导入。见 [extension-points.md](extension-points.md)、[deploy-activation.md](deploy-activation.md)。

## 加长字符串 IBA 存储列（与类型约束是两层）

| 层 | 管什么 | 手段 |
|----|--------|------|
| **类型管理器约束** | SoftType 上该属性的「字符串长度」校验/UI | 类型与属性管理；只改这里、库列不够仍存不下 |
| **`StringValue` 表列** | 值表 `VALUE` / `VALUE2` 物理宽度 | `wtCustom` + `custom_column` + 改库（下） |

存储列方案提纲（**只出方案，不代改库**；上限与 DDL 以本机 `infoReport` / `CompareSchema` 为准）：

1. `wtCustom/wt/iba/value/valueModel.properties` 增加：`StringValue.value.UpperLimit=<字符上限>`
2. `ant -f bin/tools.xml custom_column -Dgen.input=wt.iba.value`
3. 按报告改库：`StringValue` 的 **`VALUE` 与 `VALUE2` 都要加长**（只改一个会不一致）
4. 重启；再在类型管理器把该 IBA 约束长度调到业务需要（约束 ≤ 存储上限才有意义）

加长已建模的 **Name / Number**（Master MBA 列）见 [attribute-column-extend.md](attribute-column-extend.md)。
