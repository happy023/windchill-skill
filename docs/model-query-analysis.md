# Windchill 模型查询机制分析

> 基于 windchill955 项目 `ModelViewController` / `ModelHelper` 和前端 `dataviewer` 的完整分析。

## 一、核心概念

Windchill 的"模型"（Modeled Object）指通过 TypeManager 建模注册的持久化对象，包括：
- **原生对象**：WTPart、WTDocument、EPMDocument 等 Windchill 内置类型
- **客制化对象**：通过建模工具创建的业务对象（如 `ext.acme.process.model.BOPStructPicture`）

每个模型对应：
- 一个 Java 类（继承 `GenericBusinessObject` 等基类）
- 一张或多张数据库表（通过 ClassInfo → DatabaseInfo → BaseTableInfo 获取）
- 在 `modelRegistry.properties` 中注册

## 二、模型信息查询体系

### 2.1 获取模型列表

```
入口: ModelHelper.searchModelObjects(modelName, limit)

流程:
1. 读取 MappedRegistry 中的 modelRegistry.properties
   → 获取所有注册的 package → class 映射
2. 对每个 className 调用 WTIntrospector.getClassInfo(className, null)
3. 通过 classInfo.getDatabaseInfo().getBaseTableInfo().getTablename() 获取表名
4. 过滤掉表名为 "N/A" 的抽象类
5. 批量查询国际化显示名（LWCTypeDefinition / LWCLocalizablePropertyValue）
6. 按 className 排序返回
```

**关键 Windchill API：**
- `MappedRegistry.get("modelRegistry.properties", ...)` — 获取建模类注册表
- `WTIntrospector.getClassInfo(className, null)` — 获取类内省信息
- `classInfo.getDatabaseInfo().getBaseTableInfo().getTablename()` — 获取数据库表名

### 2.2 获取单个模型详情

```
入口: ModelHelper.getModelObject(modelName)

返回: ModelObject {
    displayName,     // 国际化显示名
    className,       // 全限定类名
    javaType,        // Java 类型
    tableName,       // 数据库表名
    attributes[]     // 属性列表
}
```

**属性获取流程：**
```java
// 遍历 ColumnDescriptor
for (ColumnDescriptor cd : classInfo.getDatabaseInfo()
        .getBaseTableInfo().getColumnDescriptors()) {
    String columnName = cd.getName();
    
    // ModeledObjectTableColumnDescriptors 是 Windchill 内核类
    // 包: com.ptc.tools.modeled.ModeledObjectTableColumnDescriptors
    ModeledObjectTableColumnDescriptors desc = 
        new ModeledObjectTableColumnDescriptors(classInfo, columnName);
    
    ModelAttribute attr = new ModelAttribute();
    attr.name = desc.getColdescName();        // 逻辑名（如 contextReference.key.id）
    attr.columnName = desc.getColumnName();   // 数据库列名（如 IDA3A5）
    attr.javaType = desc.getJavaType();       // Java 类型
    attr.sqlType = desc.getSqlType();         // SQL 类型
    attr.required = desc.getIsrequired();     // 是否必填
    attr.length = desc.getIslength();         // 字段长度
    attr.indexed = desc.getIndexed();         // 是否索引
    attr.unique = desc.getUnique();           // 是否唯一
}
```

### 2.3 属性排序规则

```java
// 排序优先级：
// 1. IDA2A2（主键）排第一
// 2. 名字含 ".key." 的外键字段排前面
// 3. 其余按字母序
```

### 2.4 国际化显示名查询

多表关联查询：
1. `LWCTypeDefinition` — 通过 NAME IN 条件获取 typeId
2. `LWCHardAttDefinition` — 获取属性定义的 attributeId
3. `LWCLocalizablePropertyValue` — 最终查询国际化值，关联条件：
   - `CLASSNAMEKEYC4 = 'LWCTypeDefinition'` → 限定类型级国际化
   - `IDA3C4 IN (typeIds)` → 限定类型
   - `CLASSNAMEKEYB4 = 'LWCHardAttDefinition'` → 限定硬属性国际化
   - `IDA3B4 IN (attributeIds)` → 限定属性

### 2.5 查询模型数据

```
入口: ModelHelper.getModelData(modelName, condition, limit)

流程:
1. 从 ClassInfo 获取 tableName
2. 拼装 SQL: SELECT * FROM {tableName} WHERE {conditions} FETCH FIRST {limit} ROWS ONLY
3. 通过 DbQueryUtils.queryToValueMapList 执行并返回 List<Map<String,Object>>
4. BLOB 类型字段做空值处理
```

## 三、模型关系机制

### 3.1 外键识别

**规则：** 字段名（attribute.name）含 `.key.id` 即为外键字段。

**外键字段组：** 每组包含两个字段：
- `xxx.key.classname` — 存储目标模型的类名（如 `wt.part.WTPart`）
- `xxx.key.id` — 存储目标模型记录的 ID 值（即 IDA2A2）

**关系跳转：** 通过 `classname` 列确定目标模型类名，通过 `id` 列的值作为过滤条件跳转到目标模型。

### 3.2 类型继承

通过 `GetChildrenCommand` 获取子类型：
```java
AbstractTypeModelCommand command = new GetChildrenCommand();
command.setType_id(TypeHelper.getTypeIdentifier(rootTypeName));
command.execute();
TypeIdentifier[] childTypes = command.getAnswer();
```

## 四、数据库表映射

### 4.1 类 → 表映射

```
ClassInfo → DatabaseInfo → BaseTableInfo → tablename
```

建模对象的表名遵循约定：类名去掉包路径后，按驼峰转下划线规则生成表名。
例如：`ext.acme.process.model.BOPStructPicture` → 表名类似 `BOPSTRUCTPICTURE`

### 4.2 列映射机制

Windchill 使用抽象列名（IDA2A2, IDA3A4, IDA3A5...）映射到逻辑属性名：
- 主键列：固定为 `IDA2A2`
- classname 列：`CLASSNAMEKEYA2` 等
- 外键列：`IDA3A4`（classname）、`IDA3A5`（id）等
- 业务列：`IDA3A6` 起按顺序分配

`ModeledObjectTableColumnDescriptors` 负责将抽象列名映射回逻辑属性名。

## 五、关键 Windchill API 汇总

| API | 用途 | 包 |
|-----|------|----|
| `WTIntrospector.getClassInfo()` | 获取类内省信息 | `wt.introspection` |
| `ClassInfo.getDatabaseInfo().getBaseTableInfo()` | 获取数据库表映射 | `wt.introspection` |
| `ModeledObjectTableColumnDescriptors` | 列描述符（逻辑名→列名→类型） | `com.ptc.tools.modeled` |
| `MappedRegistry.get()` | 读取建模类注册表 | `wt.util.jmx` |
| `WTTypeDefinition` / `WTTypeDefinitionMaster` | 类型定义查询 | `wt.type` |
| `TypeDefinitionReference` | 类型定义引用 | `wt.type` |
| `TypeHelper.getTypeIdentifier()` | 类型标识符 | `wt.type` |
| `GetChildrenCommand` | 获取子类型 | `wt.type` |
| `LWCTypeDefinition` | LWC 类型定义缓存 | `wt.lifecycle.lwc` |
| `LWCHardAttDefinition` | LWC 硬属性定义缓存 | `wt.lifecycle.lwc` |
| `LWCLocalizablePropertyValue` | LWC 国际化属性值 | `wt.lifecycle.lwc` |
| `TypeDefinitionServiceHelper` | 类型定义服务 | `wt.type` |
| `QuerySpec` / `PersistenceHelper.manager.find()` | 持久化查询 | `wt.query` |

## 六、前端架构参考

windchill955 的 `codebase/netmarkets/jsp/ext/dataviewer/` 实现了完整的模型浏览器：

```
index.html              — 主页面（Tailwind + DataTables + D3.js）
js/
  AppState.js           — 全局状态管理
  ModelList.js          — 左侧模型列表
  ModelDetail.js        — 模型详情（字段信息）
  ModelData.js          — 模型数据表格
  DataDetail.js         — 单条数据详情
  DataTable.js          — 表格初始化
  ModelRelationGraph.js — 模型关系图构建
  RelationGraphRenderer.js — D3.js 力导向图
  Navigation.js         — 面包屑导航
  Utils.js              — 外键识别 isForeignKey
```

### 前端调用后端接口方式

```
cal.ModelView.getModelObjectsAsync(limit, cb, errCb)
cal.ModelView.searchModelObjectsAsync(modelName, limit, cb, errCb)
cal.ModelView.getModelObjectAsync(modelName, cb, errCb)
cal.ModelView.getModelDataAsync(modelName, condition, limit, cb, errCb)
```

## 七、对 AI Agent 的价值

当 AI agent 需要处理 Windchill 对象但不确定其结构时，可通过以下步骤获取信息：

1. **发现模型**：`wc type list` 列出所有可用类型（`--limit` 控制返回数），从中挑目标类型
2. **查看结构**：`wc type show <类名>` 获取完整字段定义、数据库映射
3. **理解关系**：通过外键字段（`.key.classname` / `.key.id`）识别关联模型
4. **探查数据**：`wc type data <类名> [--where-clause ...]` 查看实际数据样例
5. **写 SQL**：知道表名和列映射后，用 `wc db query` 精确查询
6. **调 API**：知道类名和方法后，用 `wc api call/invoke` 调用业务接口
