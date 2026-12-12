# Windchill IBA 查询与 SQL 优化速查

> 来源：
> - `learning-notes/windchill/Windchill - 高级查询库QsHelper-qshelper.md`
> - `learning-notes/windchill/Windchill - IBA查询.md`
> - `learning-notes/windchill/IBA查询优化.md`
> 用途：写 Java 高级查询、排查/优化 IBA 相关 SQL 时的参考。

## QsHelper：高级查询封装库

对 Windchill 高级查询（QuerySpec）的简单封装，让查询代码从几十行简化到十几行。
开源：gitee.com/happy0232/windchill955（apidoc：apidoc.gitee.com/happy0232/windchill955）

### 实例方法速查

```java
QsHelper qs = new QsHelper(WTPart.class);        // 传入主类

// 需要关联其他表（注意后续要补连接条件）
// qs.appendClassList(WTPartMaster.class, true);

qs.equal(WTPart.class, "LATESTITERATIONINFO", 1);                  // 最新版
qs.andEqual(WTPart.class, "IDA3MASTERREFERENCE", WTPartMaster.class, "IDA2A2");  // 关联 Master
qs.andEqual(WTPart.class, "IDA3VIEW", View.class, "IDA2A2");       // 关联视图
qs.andEqual("WTPARTNUMBER", "<零件编号>");                          // 编号过滤
qs.andEqual(View.class, "NAME", "<零件视图>");                      // 视图名过滤
qs.andIn(WTPart.class, "STATECHECKOUTINFO", new String[]{"c/i", "wrk"});  // 检入/检出工作副本
qs.andEqualIBA("<IBA属性名>", "<IBA属性值>");                        // IBA 条件（子查询实现）
qs.orderBy(WTPart.class, "CREATESTAMPA2", false);                   // 排序

WTPart part = qs.findObject(WTPart.class);                          // 取单个
List<WTPart> parts = qs.findLatestList(WTPart.class);               // 过滤出最新版本列表
QueryResult qr = qs.find();                                         // 原生 QueryResult
String sql = qs.toString();                                         // 获取生成的 SQL
QuerySpec querySpec = qs.getQs();                                   // 拿原生 QuerySpec 继续扩展
```

命名约定：
- 不带 `and`/`or` 开头的方法（如 `equal`）直接拼接条件；
- `and` 开头自动加 `AND` 连接符，`or` 开头自动加 `OR`；
- 另有单独的 `qs.and()` / `qs.or()` 方法。

### 静态方法速查

```java
WTPartMaster master = QsHelper.findObjectBy(WTPartMaster.class, "WTPartNumber", "<零件编号>");
List<WTPartMaster> masters = QsHelper.findListBy(WTPartMaster.class, "NAME", "<零件名称>");
int count = QsHelper.countBy(WTPartMaster.class, "NAME", "<零件名称>");
List<WTPart> parts = QsHelper.findListByIBA(WTPart.class, "<IBA属性名>", "<IBA属性值>");
```

### 注意

- **列名都是数据库列名，不是 ClassAttribute**（如 `IDA3MASTERREFERENCE`，不是逻辑名）。
- 多 IBA 条件 + 类型条件组合示例（含软类型过滤 `SoftTypeConstant`）：

```java
QsHelper qs = new QsHelper(WTPart.class);
qs.inIBA("ProductModel", catalogNames.toArray(new String[0]));
qs.andEqualIBA("ProcessingObjectType", planProcessingObjectType);
QsUtils.appendAndWCTypeCondition(qs, SoftTypeConstant.TYPE_PART_PRODUCTMATERIALS);
```

## IBA 查询生成的 SQL 形态

`andEqualIBA` 在 QsHelper 中通过**子查询**实现，生成 SQL 结构如下：

```sql
SELECT A0.* FROM WTPart A0
WHERE (A0.IDA2A2 IN (
    SELECT V0.IDA3A4 FROM StringValue V0
    WHERE (V0.IDA3A6 IN (
        SELECT D0.IDA2A2 FROM StringDefinition D0
        WHERE (D0.NAME = 'ProductModel')))
      AND (V0.CLASSNAMEKEYA4 = 'wt.part.WTPart')
      AND (WTPrefixPK.Prefix(V0.VALUE) IN ('P321','P301','MAGIC','P32','P30'))))
  AND (A0.IDA2TYPEDEFINITIONREFERENCE IN (
    SELECT TP0.IDA2A2 FROM WTTypeDefinition TP0, WTTypeDefinitionMaster TP0B
    WHERE (TP0.idA3masterReference = TP0B.idA2A2)
      AND (TP0.NAME = 'com.acme.ProductMaterials')))
```

要点：
- IBA 条件 = `holder.IDA2A2 IN (SELECT VALUE表.IDA3A4 FROM VALUE表 WHERE 定义名 + CLASSNAMEKEYA4 + 值)`；
- 类型条件 = `IDA2TYPEDEFINITIONREFERENCE IN (SELECT ... FROM WTTypeDefinition ...)`；
- 枚举型 IBA 走 `WTPrefixPK.Prefix(VALUE)` 函数索引。

## 手写 IBA SQL 的优化经验

原 SQL 常见问题（多 IBA 条件时把 `StringDefinition` / `StringValue` 直接 JOIN 在 FROM 里，无索引列 `VALUE`/`VALUE2` 全表扫描）：

1. **`VALUE`/`VALUE2` 列没有索引**，但建立了函数索引 `WTPREFIXPK.PREFIX("VALUE")`——等值/前缀匹配用 `WTPrefixPK.Prefix(VALUE)`，不要裸写 `VALUE = ...`。
2. **先查出各 `StringDefinition` 的 `IDA2A2`**，再查值表，避免每行重复 JOIN 定义表。

推荐写法（UNION ALL 合并各 IBA 条件的结果集）：

```sql
SELECT A0.*
FROM WTPart A0
WHERE (A0.latestiterationInfo = 1) AND (A0.idA3view = 25342) AND (A0.statestate <> 'NEWITEM')
  AND (A0.idA3containerReference NOT IN (214107066,1654366,5047907))
  AND A0.idA2A2 IN (
    -- 条件1：DreameProductLineNew = '吸尘器'
    SELECT A2.idA3A4
    FROM StringValue A2
    WHERE A2.CLASSNAMEKEYA4 = 'wt.part.WTPart'
      AND A2.idA3A6 = <'DreameProductLineNew'的IDA2A2>
      AND A2.value = '吸尘器'

    UNION ALL

    -- 条件2：Classification = '040100'
    SELECT A2.idA3A4
    FROM StringValue A2
    WHERE A2.CLASSNAMEKEYA4 = 'wt.part.WTPart'
      AND A2.idA3A6 = <'Classification'的IDA2A2>
      AND A2.value = '040100'

    UNION ALL

    -- 条件3：DreameStandardName IN (...)
    SELECT A2.idA3A4
    FROM StringValue A2
    WHERE A2.CLASSNAMEKEYA4 = 'wt.part.WTPart'
      AND A2.idA3A6 = <'DreameStandardName'的IDA2A2>
      AND "WTPREFIXPK"."PREFIX"(A2.value) IN ('握手','握手上盖','握手下盖','握手后盖','手持风道','手持风道上盖')
  )
```

优化要点小结：
- 每个 IBA 条件单独子查询再 `UNION ALL`，避免 FROM 里多个 `StringDefinition`/`StringValue` 笛卡尔式 JOIN；
- 定义表先取 ID（一次查询），值表只用 `IDA3A6`、`CLASSNAMEKEYA4`、`VALUE`/函数索引列；
- 保留基础过滤（`latestiterationInfo`、视图、状态、容器排除）先行缩小集合。
