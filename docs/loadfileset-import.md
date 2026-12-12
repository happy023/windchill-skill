# Windchill LoadFileSet 导入机制分析

> 基于实际项目 `D:\path\to\project\loadFiles\ext\acme\mpm\types\` 中的 XML 文件和 Windchill 源码反编译分析。

## 一、执行命令

```bash
# 进入 windchill shell 后执行
windchill wt.load.LoadFileSet -file <xml文件路径> -Unattended -NoServerStop -u <站点管理员> -p <密码>
```

| 参数 | 必填 | 说明 |
|------|------|------|
| `-file` | 是 | LoadFileSet XML 文件的绝对路径（或相对 WT_HOME 的路径） |
| `-Unattended` | 推荐 | 无人值守模式，不弹确认对话框 |
| `-NoServerStop` | 推荐 | 不停止服务器，加载过程在线完成 |
| `-u` | 是 | Windchill 站点管理员用户名 |
| `-p` | 是 | 站点管理员密码（**不要写在命令行历史中**） |
| `-descr` | 否 | 加载描述文字 |

**Java 入口类**：`wt.load.LoadFileSet`（main 方法），最终调用 `wt.load.LoadFromFile.doLoadFileSet()`。

## 二、XML 文件结构

XML 遵循 `standardX26.dtd`（NmLoader 格式），采用 CSV 风格标签装载 Windchill 类型系统。

### 2.1 完整文件模板

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE NmLoader SYSTEM "standardX26.dtd">
<NmLoader>
   <!-- 1. 图标根路径（必须） -->
   <csvTypeNodeIconRoot handler="com.ptc.core.lwc.server.TypeDefinitionLoader.getIconRoot">
      <csviconRoot></csviconRoot>
   </csvTypeNodeIconRoot>

   <!-- 2. 开始处理类型 -->
   <csvBeginTypes handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessTypes"/>

   <!-- 3. 类型定义 -->
   <csvBeginTypeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessTypeDefinition">
      <csvattTemplate>LWCTYPE</csvattTemplate>
      <csvnameSpace/>
      <csvname>目标类型内部名（如 ext.acme.mpm.xxx.XxxType）</csvname>
      <csvcontainerDomain/>
      <csvtypeParent>父类型内部名（如 wt.part.WTPart）</csvtypeParent>
   </csvBeginTypeDefView>

   <!-- 类型属性（displayName / description / icon / tooltip / instantiable 等） -->
   <csvPropertyValue handler="com.ptc.core.lwc.server.TypeDefinitionLoader.processTypePropertyValue">
      <csvname>displayName</csvname>
      <csvisDefault>false</csvisDefault>
      <csvvalue>中文显示名</csvvalue>
   </csvPropertyValue>

   <!-- 4. 属性定义（可多个） -->
   <csvBeginAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessAttributeDefinition">
      <csvname>属性逻辑名（如 myCustomAttr）</csvname>
      <csvattDefClass>com.ptc.core.lwc.server.LWCIBAAttDefinition</csvattDefClass>
      <csvdatatype>java.lang.String</csvdatatype>
      <csvIBA/>
      <csvQoM/>
      <csvviewStyle/>
      <csveditStyle/>
      <csvdefaults/>
   </csvBeginAttributeDefView>
   <csvPropertyValue handler="com.ptc.core.lwc.server.TypeDefinitionLoader.processAttributePropertyValue">
      <csvname>displayName</csvname>
      <csvisDefault>false</csvisDefault>
      <csvvalue>属性中文显示名</csvvalue>
   </csvPropertyValue>
   <csvEndAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessAttributeDefinition"/>

   <!-- 5. 结束 -->
   <csvEndTypeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessTypeDefinition"/>
   <csvEndTypes handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessTypes"/>
</NmLoader>
```

### 2.2 关键标签说明

| 标签 | 说明 |
|------|------|
| `<csvname>` | 类型/属性的内部逻辑名 |
| `<csvtypeParent>` | 父类型。给已有类型新增属性时**留空** |
| `<csvattDefClass>` | 属性定义类：`LWCIBAAttDefinition`（IBA 软属性）或 `LWCHardAttDefinition`（硬属性） |
| `<csvdatatype>` | Java 数据类型：`java.lang.String`、`java.lang.Boolean`、`java.lang.Integer`、`java.lang.Double`、`java.lang.Long` 等 |
| `<csvIBA/>` | 标记为 IBA 软属性（空标签）；硬属性不写此行 |
| `<csvQoM/>` | 计量单位（Quantity of Measure），普通属性留空 |
| `<csvvalue>` | 属性实际值；`displayName` 时填中文显示名 |

### 2.3 常见数据类型

| `csvdatatype` | 对应 |
|---------------|------|
| `java.lang.String` | 字符串（STR） |
| `java.lang.Boolean` | 布尔（BOOL） |
| `java.lang.Integer` | 整数（INT） |
| `java.lang.Double` | 浮点（REAL） |
| `java.lang.Long` | 长整数 |
| `java.sql.Timestamp` | 日期时间 |
| `java.lang.Float` | 单精度浮点 |

## 三、两种属性定义方式

### 方式一：全局 IBA 属性池（csvAttrDefinizer）

```xml
<csvAttrDefinizer handler="wt.iba.definition.DefinitionLoaderWithCache.createAttrDefinizer">
   <csvname>IsTempMaterial</csvname>
   <csvhierarchyDisplayName>是否临时物料</csvhierarchyDisplayName>
   <csvorganizerPaths>ACME/Part</csvorganizerPaths>
   <csvdefinitionPaths/>
   <csvdisplay_name>是否临时物料(temp material)</csvdisplay_name>
   <csvdescription>是否临时物料</csvdescription>
   <csvdata_type>STR</csvdata_type>
   <csvQoMName/>
   <csvnameValuePairs/>
   <csvlogicalIdentifier>IsTempMaterial</csvlogicalIdentifier>
</csvAttrDefinizer>
```

- handler: `wt.iba.definition.DefinitionLoaderWithCache.createAttrDefinizer`
- 用 `csvdata_type`（简写）而非 `csvdatatype`（全限定名）
- 支持 `ORG` 类型作为组织器（organizer），可嵌套
- **不绑定到具体类型**——只是把属性加入全局 IBA 池，后续通过 TypeAttribute 关联

### 方式二：直接在类型上定义属性（csvBeginAttributeDefView）

```xml
<csvBeginAttributeDefView handler="...beginProcessAttributeDefinition">
   <csvname>myAttr</csvname>
   <csvattDefClass>com.ptc.core.lwc.server.LWCIBAAttDefinition</csvattDefClass>
   <csvdatatype>java.lang.String</csvdatatype>
   <csvIBA/>
   ...
</csvBeginAttributeDefView>
```

- 直接绑定到当前 `<csvBeginTypeDefView>` 指定的类型
- 适合给已有类型新增单个属性

## 四、加载行为：增量 merge，安全无侵入

**核心原则：Windchill 的 TypeDefinitionLoader 按名称匹配，只处理 XML 中列出的元素。**

| 场景 | 行为 |
|------|------|
| XML 中只含一个类型、一个属性 | 只更新那个类型的那一个属性 |
| 属性名已存在 | 更新该属性的 displayName / description 等，**不改变逻辑结构** |
| 属性名不存在 | 新增该属性到目标类型 |
| XML 中未列出的属性 | **完全不受影响**——不删除、不修改、不覆盖 |
| XML 中未列出的类型 | **完全不受影响**——其他类型的属性不变 |

**结论：用最小化 XML（只含目标类型 + 新属性定义）执行 LoadFileSet 导入，只会增量添加一个属性，不会影响任何已有数据。**

## 五、最小化示例：给已有类型新增 IBA 属性

假设要往 `ext.acme.mpm.auxmaterial.model.AMOrder`（辅料单）类型新增一个 `testAttr` 属性（字符串，中文名"测试属性"）：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE NmLoader SYSTEM "standardX26.dtd">
<NmLoader>
   <csvTypeNodeIconRoot handler="com.ptc.core.lwc.server.TypeDefinitionLoader.getIconRoot">
      <csviconRoot></csviconRoot>
   </csvTypeNodeIconRoot>
   <csvBeginTypes handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessTypes"/>
   <csvBeginTypeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessTypeDefinition">
      <csvattTemplate>LWCTYPE</csvattTemplate>
      <csvnameSpace/>
      <csvname>ext.acme.mpm.auxmaterial.model.AMOrder</csvname>
      <csvcontainerDomain/>
      <csvtypeParent/>
   </csvBeginTypeDefView>
   <csvBeginAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessAttributeDefinition">
      <csvname>testAttr</csvname>
      <csvattDefClass>com.ptc.core.lwc.server.LWCIBAAttDefinition</csvattDefClass>
      <csvdatatype>java.lang.String</csvdatatype>
      <csvIBA/>
      <csvQoM/>
      <csvviewStyle/>
      <csveditStyle/>
      <csvdefaults/>
   </csvBeginAttributeDefView>
   <csvPropertyValue handler="com.ptc.core.lwc.server.TypeDefinitionLoader.processAttributePropertyValue">
      <csvname>displayName</csvname>
      <csvisDefault>false</csvisDefault>
      <csvvalue>测试属性</csvvalue>
   </csvPropertyValue>
   <csvEndAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessAttributeDefinition"/>
   <csvEndTypeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessTypeDefinition"/>
   <csvEndTypes handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessTypes"/>
</NmLoader>
```

执行：
```bash
windchill wt.load.LoadFileSet -file temp_attr.xml -Unattended -NoServerStop -u wcadmin -p ******
```

## 六、后续步骤

1. 执行后 Windchill 会输出加载日志，确认属性添加成功
2. IBA 属性通常**不需要重启 MethodServer** 即可在 UI 中看到
3. 如果在 Java 代码中通过 `IBAUtils` 读写该属性，新的 MethodServer 实例会自动识别
4. 可通过 `wc type show <类型名>` 验证新属性是否出现
