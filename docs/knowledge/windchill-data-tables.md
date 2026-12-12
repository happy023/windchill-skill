# Windchill 数据表 / 列名速查

> 来源：`learning-notes/windchill/Windchill - 数据表总结-windchill-datatables.md`
> 用途：写 SQL、解析 `wc db query` 结果、阅读 `wc type show` 输出时的列名参考。
> 与 `wc type show <类名>` 的关系：type show 给出建模对象字段→列名映射，本表是**通用/软属性/枚举等非建模表**的手工速查。

## 一般规律

| 列 | 含义 |
|---|---|
| `CLASSNAMEKEYA_`（_ 为数字） | holder 对象的 Class 名（与 `IDA3A_` 对应） |
| `IDA3A_`（_ 为数字） | 关联对象的 ID（与 `CLASSNAMEKEYA_` 对应） |

即：`CLASSNAMEKEYA4` ↔ `IDA3A4` 成对出现，数字相同表示互相引用。

## 版本对象的通用列（Master + 迭代）

适用于工序、工步、零件等具有版本的对象；`*Master` 表示 Master 对象。

| 数据库列 | 含义 |
|---|---|
| `VERSIONIDA2VERSIONINFO` | 大版本，如 `A` |
| `UPDATECOUNTA2` | 小版本，如 `2` |
| `IDA2A2` | 对象唯一 ID |
| `CLASSNAMEA2A2` | Class 名（硬编码于对象上） |
| `IDA3MASTERREFERENCE` | 对应 Master 对象的 `IDA2A2` |
| `LATESTITERATIONINFO` | 是否最新版本：`1` 是 / `0` 否 |
| `NAME` | 名称（在 Master 上） |
| `WTPARTNUMBER` | 编号（在 Master 上） |
| `IDA2TYPEDEFINITIONREFERENCE` | 类型，对应 `WTTypeDefinition.IDA2A2` |
| `IDA3VIEW` | 视图，对应 `View.IDA2A2` |
| `STATECHECKOUTINFO` | 检出状态：`wrk` 工作副本 / `c/o` 原始副本；检入状态 `c/i` |
| `IDA3CONTAINERREFERENCE` | 所在容器（`PDMLinkProduct` 等）的 `IDA2A2` |
| `STATESTATE` | 工作状态（`INWORK`、`RELEASED` 等） |
| `CREATESTAMPA2` | 创建时间 |
| `UPDATESTAMPA2` | 更新时间 |

## 软属性（IBA）定义表

| 表名 | 含义 |
|---|---|
| `STRINGDEFINITION` | 字符串类型属性定义 |
| `FLOATDEFINITION` | 浮点型类型属性定义 |
| `INTEGERDEFINITION` | 整型数字类型属性定义 |
| `BOOLEANDEFINITION` | 布尔类型属性定义 |
| `TIMESTAMPDEFINITION` | 时间类型属性定义 |

定义表公共列：

| 列 | 含义 |
|---|---|
| `IDA2A2` | ID |
| `NAME` | 属性名 |
| `DESCRIPTION` | 描述 |
| `DISPLAYNAME` | 显示名称 |

## 软属性值表

| 表名 | 含义 |
|---|---|
| `STRINGVALUE` | 字符串类型值 |
| `FLOATVALUE` | 浮点型值 |
| `INTEGERVALUE` | 整型值 |
| `BOOLEANVALUE` | 布尔值 |
| `TIMESTAMPVALUE` | 时间值 |

值表公共列：

| 列 | 含义 |
|---|---|
| `IDA2A2` | ID |
| `VALUE` | 值（部分表还有 `VALUE2`，如 `wStringValue`） |
| `IDA3A4` | holder 对象的 `IDA2A2` |
| `CLASSNAMEKEYA4` | holder 对象 Class 名（非软类型） |
| `IDA3A6` | 对应 `*Definition` 的 `IDA2A2` |

> 注意：值表里 `VALUE`/`VALUE2` 通常**没有索引**；可用的索引是函数索引
> `WTPREFIXPK.PREFIX("VALUE")`。详见 `windchill-iba-query.md`。

## 枚举（LWCEnumeration）

查询枚举值的 SQL 示例：

```sql
select t5.*, t4.name
from LWCENUMERATIONENTRYLINK t
left join LWCPROPERTYVALUE t3 on t.ida2a2 = t3.ida3b4
where t.ida3a4 = 363353            -- LWCEnumerationDefinition 的 IDA2A2
order by t3.value
left join LWCENUMERATIONENTRY t4 on t4.ida2a2 = t5.ida3b4
```

| 表 | 说明 |
|---|---|
| `LWCENUMERATIONENTRYLINK` | 枚举定义→条目 的关联（`IDA3A4` = 定义 ID，`IDA3B4` = 条目 ID） |
| `LWCENUMERATIONENTRY` | 枚举条目（`NAME`、`IDA2A2`） |
| `LWCPROPERTYVALUE` | 条目排序值等属性（`IDA3B4` = 条目 ID） |

### LWCEnumerationBasedConstraint - 枚举约束

| 列 | 含义 |
|---|---|
| `CLASSNAMEKEYB4` | `com.ptc.core.lwc.server.LWCIBAAttDefinition` |
| `IDA3B4` | 所属 IBA 定义 `LWCIBAAttDefinition.IDA2A2` |
| `CLASSNAMEKEYC4` | `com.ptc.core.lwc.server.LWCTypeDefinition` |
| `IDA3C4` | 对象类型 `LWCTypeDefinition.IDA2A2` |
| `CLASSNAMEKEYA5` | `com.ptc.core.lwc.server.LWCEnumerationDefinition` |
| `IDA3A5` | `LWCLocalizablePropertyValue.IDA3C4` |
| `CLASSNAMEKEYA4` | `com.ptc.core.lwc.server.LWCConstraintRuleDefinition` |
| `IDA3A4` | （约束规则定义） |

### LWCLocalizablePropertyValue - 枚举值

| 列 | 含义 |
|---|---|
| `IDA3C4` | `LWCEnumerationBasedConstraint.IDA3A5` |
| `IDA3B4` | `LWCEnumerationEntry.IDA2A2` |

## LWC 全局属性定义（IBA 定义）

### LWCIBAAttDefinition

| 列 | 含义 |
|---|---|
| `IDA3A5` | 属性所在类型，对应 `LWCTypeDefinition.IDA2A2` |
| `IDA3B5` | 属性定义类型，对应 `LWCDatatypeDefinition.IDA2A2` |
| `CLASSNAMEKEYA7` | 具体定义类型名，如 `wt.iba.definition.StringDefinition` |
| `IDA3A7` | 具体定义类型 ID，如 `StringDefinition.IDA2A2` |

### LWCTypeDefinition

软属性关联的 `LWCTypeDefinition`；对象软类型关联的是 `WTTypeDefinition`。
两者关系/区别暂不明确——写 SQL 时注意软属性走 LWC 系列表，对象类型走 WTTypeDefinition。

### LWCDatatypeDefinition - 数据类型定义

| HANDLERCLASSNAME | NAME |
|---|---|
| `com.ptc.core.lwc.common.datatypes.ReferenceDatatypeHandler` | `com.ptc.core.meta.common.TypeInstanceIdentifier` |
| `com.ptc.core.lwc.common.datatypes.LongDatatypeHandler` | `java.lang.Long` |
| `com.ptc.core.lwc.common.datatypes.StringDatatypeHandler` | `java.lang.String` |
| `com.ptc.core.lwc.common.datatypes.TimestampDatatypeHandler` | `java.sql.Timestamp` |
| `com.ptc.core.lwc.common.datatypes.BooleanDatatypeHandler` | `java.lang.Boolean` |
| `com.ptc.core.lwc.common.datatypes.DoubleDatatypeHandler` | `java.lang.Double` |
| `com.ptc.core.lwc.common.datatypes.RichTextDataTypeHandler` | `com.ptc.core.richtext.HTMLText` |
| `com.ptc.core.lwc.common.datatypes.FloatingPointDatatypeHandler` | `com.ptc.core.meta.common.FloatingPoint` |
| `com.ptc.core.lwc.common.datatypes.FloatingPointWithUnitsDatatypeHandler` | `wt.units.FloatingPointWithUnits` |
| `com.ptc.core.lwc.common.datatypes.DateDatatypeHandler` | `java.sql.Date` |
| `com.ptc.core.lwc.common.datatypes.VersionReferenceDatatypeHandler` | `com.ptc.core.meta.common.impl.WCTypeInstanceIdentifier` |
| `com.ptc.core.lwc.common.datatypes.HyperlinkDatatypeHandler` | `com.ptc.core.meta.common.Hyperlink` |
| `com.ptc.core.lwc.common.datatypes.AttributeTypeIdentifierSetDatatypeHandler` | `com.ptc.core.meta.common.AttributeTypeIdentifierSet` |
| `com.ptc.core.lwc.common.datatypes.BigStringDataTypeHandler` | `com.ptc.core.text.BigString` |

## _ObjectLink 对象（对象关联表）

| 列 | 含义 |
|---|---|
| `IDA3A5` | RoleA，一般是**具体版本**的对象 |
| `IDA3B5` | RoleB，一般是 **Master**（B 怎么变化，A 始终指向同一个 B） |

## 其他

- `CLIENTTAB`：记录客制化菜单（首页菜单可在此表找到）；可通过修改它修复主页因菜单问题无法打开的问题。

## 如何获取列映射

- `wc info-report <类名>`：远程 `infoReport <类名>`，报告在远端 `<WT_HOME>/temp`（可用 `--read` 读回）。
- `wc type show <类名>`：建模对象字段→列名、Java/SQL 类型、必填/索引/唯一。
- 软属性（IBA）不属于建模对象，直接查 `StringDefinition` / `StringValue` 等表。
