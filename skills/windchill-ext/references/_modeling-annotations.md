# 建模注解全表（com.ptc.windchill.annotations.metadata）

> **深挖层**（`_` 前缀 = 非默认加载）。来源：Windchill **12.1.2.0** 官方 Javadoc
> `<WindchillJavadoc>/com/ptc/windchill/annotations/metadata/`，该包共 **29 个类型 = 20 个注解 + 9 个枚举**（`GetAccess` / `SetAccess` 是枚举，`PropertyAccessors` 是注解）。
> 选型、约束与流程见决策层 [persistence-modeling.md](persistence-modeling.md)；分层关系见 [repo-layout.md](repo-layout.md)。

**该包是唯一入口**：Javadoc 全库检索 `windchill.annotations` 只有 `com.ptc.windchill.annotations.metadata` 这一个包，没有 `annotations.db` 之类的兄弟包。

**这套注解就是官方对象的标准建模机制**：同一份 Javadoc 里 `wt.part.WTPart` 的类页直接印着它的 `@GenAsPersistable(superClass = RevisionControlled.class, interfaces = { IteratedTranslatable.class, PartVersion.class, ContentHolder.class, EffectivityManageable.class, ViewManageable.class, … })`。属性上那句 `Rose conversion note` 是从 Rational Rose 迁移到注解时保留的历史对照，不是构建方式。

**读 OOTB 类的 Javadoc 能直接拿到它的注解原文**——查平台建模行为最省事的入口。

## 顶层注解（一级，共 11 个）

| 注解 | 作用 | 必填 | 可选 |
|------|------|------|------|
| `GenAsPersistable` | 建表：属性→列 | — | `superClass`(默认 `Object`)、`interfaces`、`properties`、`foreignKeys`、`derivedProperties`、`serializable`、`dataType`、`extendable`、`versions`、`depthLock`、`tableProperties`、`iconProperties` |
| `GenAsBinaryLink` | 二元关系 | `roleA`、`roleB` | 同上 + `myRoleIsRoleA`(内部用，**勿赋值**) |
| `GenAsObjectMappable` | 聚合进**同一张表**的列 | — | 同类属性 |
| `GenAsUnPersistable` | 不落库的辅助类 | — | — |
| `GenAsPrimitiveType` | 声明基本类型封装 | — | — |
| `GenAsEnumeratedType` | 建模枚举 | — | — |
| `GenAsDatastoreSequence` | 建模序列（见下） | — | `objectName`、`seed`、`increment` |
| `GenAsDatastoreStruct` / `GenAsDatastoreArray` | 建模结构体 / 数组 | — | — |

### GenAsPersistable / GenAsBinaryLink 公共属性默认值

| 属性 | 默认 | 官方说明要点 |
|------|------|------------|
| `superClass` | `Object.class` | 必须实现 `Persistable`；**link 要用 `GenAsBinaryLink`** |
| `interfaces` | `{}` | 接口必须写在这里，不能写 Java `implements` |
| `serializable` | `Serialization.EXTERNALIZABLE_BASIC` | |
| `dataType` | `wt.introspection.DataType.DEFAULT` | admin / user 数据区分 |
| `extendable` | `false` | **客制化编译期校验**：客户继承非 extendable 类会**编译报错** |
| `versions` | `{}` | 反序列化旧版本所需的 externalization version UID |
| `depthLock` | `-1` | 取代 DepthLock 接口机制 |
| `tableProperties` | `@TableProperties` | 表名、表空间、容量、索引 |
| `iconProperties` | `@IconProperties` | 不填则继承父类图标 |

`GenAsBinaryLink.superClass` 的父类必须是实现 `BinaryLink` 的抽象/具体类（如 `ObjectToObjectLink`）。

#- ❌ 未持久化属性与 `EXTERNALIZATION_VERSION_UID` 的关系见 `persistent` 条目

## `superClass` 顺带生成什么

`superClass` 不只定接口，还决定这张表**自动多出哪些列**：

| superClass | 自动获得 |
|-----------|---------|
| 任何 `Persistable` | `idA2A2`、`classnameA2A2`、`createStampA2`、`modifyStampA2`、`updateStampA2`、**`updateCountA2`**、`markForDeleteA2`（实测某案例 44 张注解生成表全部有；同库的手写表没有） |
| `RevisionControlled` | 再加 `versionIdA2versionInfo` / `versionLevelA2versionInfo` / `versionSortIdA2versionInfo`、`branchIditerationInfo` / `iterationIdA2iterationInfo` / `latestiterationInfo`、`statestate` + `idA3A2state`、`statecheckoutInfo`、变更标记 `hasHangingChange` / `hasPendingChange` / `hasResultingChange` / `hasVariance` 等 |
| `Master` | 编号/名称相关列 |
| `WTContained` | `idA3containerReference` + `classnamekeycontainerReferen`，**并自动建该列的索引** |
| `Typed` | `idA2typeDefinitionReference` + `branchIdA2typeDefinitionRefe` |
| `ObjectToObjectLink` | `classnamekeyroleAObjectRef` + `idA3A5`、`classnamekeyroleBObjectRef` + `idA3B5` |

⚠️ **`updateCountA2` 是所有 Persistable 的通用列，不是"版本"列**；判断版本看 `version*` 三兄弟。
⚠️ 这些列名同样受 **30 字节标识符截断**影响。

## 序列（`GenAsDatastoreSequence`）

```java
@GenAsDatastoreSequence(objectName = "mySequence", seed = 1000, increment = 100)
public class MySequence extends _MySequence { }
```

取值：`PersistenceManager.getNextSequence(MySequence.class)`；非建模序列用 `getNextSequence(String)`。
Oracle 序列脚本放 `/db/sql`（多字节用 `/db/sql3`），SQL Server 用表 + 存储过程模拟。序列 DDL 用 `db/execute_sql_script.bat <脚本>` 执行。

## 表级：`@TableProperties`

| 属性 | 类型 | 默认 | 说明 |
|------|------|------|------|
| `tableName` | String | `""` | **默认取简单类名** |
| `tableSpaceName` | String | `""` | 空 = 用数据库默认表空间 |
| `oracleTableSize` | `OracleTableSize` | `SMALL` | **仅 Oracle 有效** |
| `compositeIndex1..20` | String | `"+"` | 组合索引，20 个槽 |
| `compositeUnique1..5` | String | `"+"` | 组合唯一索引，5 个槽 |

组合索引语法（官方原文要点）：

- 属性用查询框架的**点号记法**，`+` 连接
- 前导 `+` = 与父类继承来的表达式合并；**无前导 `+` = 覆盖继承**（会删掉继承的索引，"rarely desirable"）
- `""` = 删除该索引；`"+"` = 只继承
- 用 `infoReport` 核对：组合索引在报告的 `getBaseTableInfo().getCompositeIndices()`，组合唯一在 `getBaseTableInfo().getCompositeUniques()`

## 列级：`@ColumnProperties`（挂在 `@GeneratedProperty` 上）

| 属性 | 类型 | 默认 | 说明 |
|------|------|------|------|
| `columnName` | String | `"USE PROPERTY NAME"` | 按属性名生成；**显式设 `""` 表示不要这一段名字**（嵌套 ObjectMappable 时列名逐级拼接） |
| `columnType` | `ColumnType` | `USE_DEFAULT_MAPPING` | 默认按属性原始类型映射 |
| `index` | boolean | `false` | 单列索引 |
| `unique` | boolean | `false` | 单列唯一 |
| `persistent` | boolean | `true` | 见下 |
| `defaultValue` | String | `""` | **仅升级时** `alter table add column` 用；建表不用（Windchill 建行时每列都传值） |
| `tableSpaceName` | String | `""` | |
| `oracleTableSize` | `OracleTableSize` | `SMALL` | |

**`persistent = false` 的坑（官方 Note）**：未持久化的属性**不参与 `EXTERNALIZATION_VERSION_UID` 算法**。编译后再增删这类属性，UID 不变但 `writeExternal` / `readVersionXXX` 会变；若业务类保留了 `readVersionXXX` 的 override，必须手工改，否则**反序列化失败**。

## 属性级：`@GeneratedProperty`

必填 `name`、`type`。`type` 可为 Java 基本类型（`String`/`int`/`long`/`Integer`/`Timestamp`…）或 `ObjectMappable`，**不能是 `Persistable`**。

| 属性 | 类型 | 默认 | 说明 |
|------|------|------|------|
| `typeParameter` | String | `""` | 泛型 `<...>` 部分，必须写全限定名且自带 `<>` |
| `concrete` | boolean | `true` | `false` 则不生成字段、访问器变 abstract，需在子类重建模；官方建议**仅在抽象类里少用** |
| `initialValue` | String | `""` | 生成 `String foo = "bar";` 形式的字段初值；不建议写 `"null"` |
| `javaDoc` | String | `""` | |
| `supportedAPI` | `SupportedAPI` | `PRIVATE` | 生成到 javadoc 的可见性 |
| `constraints` | `PropertyConstraints` | — | |
| `columnProperties` | `ColumnProperties` | — | |
| `accessors` | `PropertyAccessors` | — | |

## 约束：`@PropertyConstraints`

| 属性 | 类型 | 默认 | 说明 |
|------|------|------|------|
| `stringCase` | `StringCase` | `DEFAULT` | 非 String 属性忽略 |
| `lowerLimit` | int | `-2147483648` | String 保持默认时按 **0** 处理 |
| `upperLimit` | int | `2147483647` | String 保持默认时按 **200** 处理；直接决定 `VARCHAR2(n)` |
| `fixedArrayLength` | int | `0` | `0` = 非定长；正数则生成 `columnName_0 … columnName_n-1`。**非定长数组与集合存为 BLOB**（列名带 `blob$` 前缀；生成脚本里是独立 `LOB (…) STORE AS` 段，**无 CLOB**） |
| `required` | boolean | `false` | 见下 |
| `changeable` | `Changeable` | `DEFAULT` | 持久化后再改是否 veto |

- `required = true` **不等于 `NOT NULL`**：字段可能属于一个本身非 required 的 `ObjectMappable`。
- 对**外键角色**，`required = true` 等价于基数 `1`，否则视为 `0..1`。收紧（`false`→`true`）支持，**放宽（`true`→`false`）不支持**。

**字符串长度封顶**：官方文档说 `upperLimit` "affects the size of the associated VARCHAR2 / NVARCHAR"，但**没有给上限**。实测某在用项目：声明 `upperLimit = 40000` 的属性生成的列仍是 `VARCHAR2(4000)`，全库无任何 `VARCHAR2` 超过 4000——**`String` 属性按 4000 字节封顶**。要更长只能拆列或改用集合属性（走 BLOB）。

## 关联：`@GeneratedForeignKey` / `@ForeignKeyRole` / `@MyRole` / `@GeneratedRole`

**`@GeneratedForeignKey`**（必填 `foreignKeyRole`）

| 属性 | 类型 | 默认 | 说明 |
|------|------|------|------|
| `foreignKeyRole` | `ForeignKeyRole` | **必填** | 被聚合端（基数 1 或 0..1）；master/iteration 关联里是 **master** 侧 |
| `name` | String | `""` | 留空则由两角色名拼接，如 `MasterIteration` |
| `superClassName` | String | `"wt.fc.ForeignKeyLink"` | 官方说「极少使用，仅为向后兼容」 |
| `myRole` | `MyRole` | — | 非聚合端；master/iteration 关联里是 **iteration** 侧 |
| `myRoleIsRoleA` | boolean | `true` | master/iteration 关联官方写 `false`——**虽然 iteration 聚合 master，但 master 拥有该关联** |

用途：基数 0..1 或 1 的关联**不必单独建 link 表**，对方存个引用即可。额外好处——零/零到一端**能像普通属性一样访问**（`part.getMaster()`），且支持 `autoNavigate` **自动导航**，省一次数据库命中（查询自动带上该角色）。

**`@GeneratedRole`**（用于 `@GenAsBinaryLink`）：`name`、`type`、`cardinality`、`owner`、`autoNavigate`、`javaDoc`、`supportedAPI`、`accessors`。A 角色通常是「强/拥有」侧。

**`@MyRole`**：`name`、`javaDoc`、`supportedAPI`、`cardinality`（`DEFAULT` 表示沿用父角色，无父则 `MANY`）、`cascade`、`accessors`。

> `cascade = false` 时，被引用的对象被成功删除后，**引用会被置 null**（不是报错）。

## 其他辅助

| 注解 | 作用 |
|------|------|
| `DerivedProperty` | 派生属性，`derivedFrom` 用路径（如 `master>number`）引用本类或父类/接口的属性 |
| `IconProperties` | `standardIcon` / `openIcon` 等；不填继承父类 |
| `PropertyAccessors` | 生成访问器的可见性与异常（`getAccess` / `setAccess`） |

## 枚举（8 个）

| 枚举 | 取值 |
|------|------|
| `Serialization` | `EXTERNALIZABLE_BASIC`（默认）等 |
| `StringCase` | `DEFAULT`、`UPPER_CASE`、`LOWER_CASE` 等 |
| `Changeable` | `DEFAULT`、`ONCE`、`VIA_OTHER_MEANS`、`NEVER` 等（决定持久化后能否再改） |
| `Cardinality` | `DEFAULT`、`ZERO_TO_ONE`、`ONE`、`ONE_TO_MANY`、`MANY` |
| `ColumnType` | `USE_DEFAULT_MAPPING` 等 |
| `OracleTableSize` | `SMALL`（默认）、`LARGE` 等 |
| `SupportedAPI` | `PRIVATE`（默认）、`PUBLIC`、`PROTECTED` |
| `GetAccess` / `SetAccess` | 访问器可见性 |

> 枚举具体常量以现场 `srclib/annotations.jar` 为准，本表不穷举。

## 与其它文档

- 能力选型 / 索引 / 硬约束 / 流程：[persistence-modeling.md](persistence-modeling.md)
- 目录布局与分层：[repo-layout.md](repo-layout.md)
- 拉模与 `custom_column` 命令：[ops-commands.md](ops-commands.md)