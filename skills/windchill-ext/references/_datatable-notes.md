---
title: Windchill - 数据表总结
date: 2022-04-08 11:02:36.823
updated: 2022-04-08 11:02:36.823
url: /archives/windchill-datatables.html
categories: Windchill
tags: Windchill
---

> **深挖层**（`_` 前缀 = 非默认加载）：长表字典。Agent 日常走 [oid-query.md](oid-query.md)（通用列名规律）与 [attributes-iba.md](attributes-iba.md)（软属性表结构）；仅在需要全量表名清单或个案笔记时读本文。

以下是我总结的windchill数据库列名含义，如有问题请不吝指正。

> 通用列名规律见 [oid-query.md](oid-query.md)；软属性表结构与 LWC 元数据要点见 [attributes-iba.md](attributes-iba.md)。本文补充长表字典与个案笔记。


### 汇总介绍

| 数据库表名 | 含义 |
| --- | --- |
| CLIENTTAB | 记录客制化菜单，大概是，反正首页的的菜单可以在这里找到 |


可通过修改CLIENTTAB表来修复主页因为菜单问题无法打开问题
![Alt text](./_client-tab.png)


### 一般规律
| 数据库列 | 含义 |
| --- | --- |
| CLASSNAMEKEYA_ | _是数字，和IDA3A_对应 |
| IDA3A_ | _是数字，和CLASSNAMEKEYA_对应 |


### 通用属性
这里主要指的工序、工步、零件等具有版本的对象。
注：下面*Master-表示Master对象

| 数据库列 | 含义 |
| --- | --- |
| VERSIONIDA2VERSIONINFO | 大版本，如 A |
| UPDATECOUNTA2  | 小版本，如 2 |
| IDA2A2 | 唯一ID |
| CLASSNAMEA2A2 | 
 |
| IDA3MASTERREFERENCE | 对应Master对象的IDA2A2 |
| LATESTITERATIONINFO | 是否为最新版本，
1 - 是；0 - 否 |
| NAME | 名称，在Master上 |
| WTPARTNUMBER | 编号，在Master上 |
| IDA2TYPEDEFINITIONREFERENCE | 类型，对应WTTypeDefinition的IDA2A2 |
| IDA3VIEW | 视图，对应View的IDA2A2 |
| STATECHECKOUTINFO | 检出状态，检出状态：wrk-工作副本,c/o原始副本；
检入状态：c/i |
| IDA3CONTAINERREFERENCE | 所在容器PDMLinkProduct的IDA2A2 |
| STATESTATE | 工作状态（INWORK、RELEASED等状态） |
| CREATESTAMPA2 | 创建时间 |
| UPDATESTAMPA2 | 更新时间 |

### 软属性名
软属性表

| STRINGDEFINITION | 符串类型属性定义 |
| --- | --- |
| FLOATDEFINITION | 浮点型类型属性定义 |
| INTEGERDEFINITION | 整型数字类型属性定义 |
| BOOLEANDEFINITION | 布尔类型属性定义 |
| TIMESTAMPDEFINITION | 时间类型属性定义 |

属性列，以上表的列是一样的

| 数据库列 | 含义 |
| --- | --- |
| IDA2A2 | ID |
| NAME | 属性名 |
| DESCRIPTION | 描述 |
| DISPLAYNAME | 显示名称 | 

### 软属性值
| STRINGERVALUE | 符串类型值定义 |
| --- | --- |
| FLOATVALUE | 浮点型类型值定义 |
| INTEGERVALUE | 整型数字类型值定义 |
| BOOLEANVALUE | 布尔类型值定义 |
| TIMESTAMPVALUE | 时间类型值定义 |

| 数据库列 | 含义 |
| --- | --- |
| IDA2A2 | ID |
| VALUE | 值 |
| IDA3A4 | holder对象的IDA2A2 |
| CLASSNAMEKEYA4 | holder对象Class名称，非软类型 |
| DIA3A6 | StringDefinition的IDA2A2 |

### LWCEnumerationBasedConstraint - 枚举定义
| CLASSNAMEKEYB4 | com.ptc.core.lwc.server.LWCIBAAttDefinition |
| --- | --- |
| IDA3B4 | 所属IBA定义LWCIBAAttDefinition的IDA2A2 |
| CLASSNAMEKEYC4 | com.ptc.core.lwc.server.LWCTypeDefinition |
| IDA3C4 | 对象类型LWCTypeDefinition的IDA2A2 |
| CLASSNAMEKEYA5 | com.ptc.core.lwc.server.LWCEnumerationDefinition |
| IDA3A5 | LWCLocalizablePropertyValue的IDA3C4 |
| CLASSNAMEKEYA4 | com.ptc.core.lwc.server.LWCConstraintRuleDefinition |
| IDA3A4 |  | 

### LWCLocalizablePropertyValue - 枚举值
| IDA3C4 | LWCEnumerationBasedConstraint的IDA3A5 |
| --- | --- |
| IDA3B4 | LWCEnumerationEntry的IDA2A2 |
|  |  |


### _ObjectLink对象
| RoleA | IDA3A5 | RoleA一般是具体版本的对象 |
| --- | --- | --- |
| RoleB | IDA3B5 | RoleB一般是Master，即不管B怎么变化，A都始终指向一样的B |
|  |  |  |


### LWCIBAAttDefinition - 全局属性定义

| IDA3A5 | 属性所在类型，对应LWCTypeDefinition的IDA2A2 |
| --- | --- |
| IDA3B5 | 属性定义类型，对应LWCDatatypeDefinition的IDA2A2 |
| CLASSNAMEKEYA7 | 具体定义类型名，如wt.iba.definition.StringDefinition |
| IDA3A7 | 具体定义类型ID，如StringDefinition的IDA2A2 |

### LWCTypeDefinition
暂不清楚LWCTypeDefinition和WTTypeDefinition是什么关系和区别。软属性关联的LWCTypeDefinition，对象软类型关联的WTTypeDefinition

### LWCDatatypeDefinition - 数据类型定义表
| HANDLERCLASSNAME                                                            | NAME |
| --- | --- |
| com.ptc.core.lwc.common.datatypes.ReferenceDatatypeHandler | com.ptc.core.meta.common.TypeInstanceIdentifier |
| com.ptc.core.lwc.common.datatypes.LongDatatypeHandler | java.lang.Long |
| com.ptc.core.lwc.common.datatypes.StringDatatypeHandler | java.lang.String |
| com.ptc.core.lwc.common.datatypes.TimestampDatatypeHandler | java.sql.Timestamp |
| com.ptc.core.lwc.common.datatypes.BooleanDatatypeHandler | java.lang.Boolean |
| com.ptc.core.lwc.common.datatypes.DoubleDatatypeHandler | java.lang.Double |
| com.ptc.core.lwc.common.datatypes.RichTextDataTypeHandler | com.ptc.core.richtext.HTMLText |
| com.ptc.core.lwc.common.datatypes.FloatingPointDatatypeHandler | com.ptc.core.meta.common.FloatingPoint |
| com.ptc.core.lwc.common.datatypes.FloatingPointWithUnitsDatatypeHandler | wt.units.FloatingPointWithUnits |
| com.ptc.core.lwc.common.datatypes.DateDatatypeHandler | java.sql.Date |
| com.ptc.core.lwc.common.datatypes.VersionReferenceDatatypeHandler | com.ptc.core.meta.common.impl.WCTypeInstanceIdentifier |
| com.ptc.core.lwc.common.datatypes.HyperlinkDatatypeHandler | com.ptc.core.meta.common.Hyperlink |
| com.ptc.core.lwc.common.datatypes.AttributeTypeIdentifierSetDatatypeHandler | com.ptc.core.meta.common.AttributeTypeIdentifierSet |
| com.ptc.core.lwc.common.datatypes.BigStringDataTypeHandler | com.ptc.core.text.BigString |


#### 

