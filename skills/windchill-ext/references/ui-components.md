# DataUtility / Filter / ComponentBuilder 实务

## DataUtility

控制属性或表格列的渲染与取值。继承 `DefaultDataUtility` / `AbstractDataUtility`，实现 `getDataValue`。

接口 `com.ptc.core.components.descriptor.DataUtility` 的三个方法：

| 方法 | 何时被调用 |
|---|---|
| `setModelData(component_id, List, mc)` | **整列取数前一次**。要批量预取就重写它，否则每行各查一次 |
| `getDataValue(component_id, datum, mc)` | 每行每格一次，返回 GUIComponent |
| `getLabel(component_id, mc)` | 取标签；`AbstractDataUtility` 有默认实现 |

步骤：

1. 实现类  
2. xconf 注册，`selector` = 布局 Data Utility 名或列 `dataUtilityId`  
3. 挂到组件上（二选一，见下）
4. `xconfmanager -p` → 重启  

xconf：

```xml
<Service context="default" name="com.ptc.core.components.descriptor.DataUtility">
  <Option requestor="java.lang.Object" cardinality="duplicate"
          serviceClass="com.example.du.XxxDataUtility"
          selector="myDataUtilityId"/>
</Service>
```

`xconfmanager -p` 合并后落 `codebase/service.properties`，行形态：
`wt.services/svc/<context>/<服务名>/<selector>/<requestor>/<序号>=<实现类>/<cardinality>`。
**按名称快速定位实现类**：`wc datautility <selector>`（windchill-cli；`--exact` 精确匹配、
`--which` 顺带查类加载位置、`--source` 找注册来源 xconf；同机制 `--service` 可查 Filter 等其它服务）。

### 挂载点只有两处

| 路径 | 怎么挂 | 适用 |
|---|---|---|
| **MVC 设计** | 列上 `col.setDataUtilityId("myDataUtilityId")` | 表格 / 树 / 属性面板 |
| **Type Managed 布局** | Type and Attribute Management 里给该属性填 Data Utility Id | 向导 / 信息页属性面板 |

两处都不挂 → 平台用默认 DataUtility，表现为"改了没生效"。**先确认挂在哪**，再改类。

xconf `selector` 配好但没挂载到任何列/属性上，是这个问题最常见的形态。

### ModelContext 与常用组件

| API | 用途 |
|---|---|
| `mc.getDescriptor()` / `getProperties()` | 取组件描述元数据（id / label / mode / type） |
| `mc.getRawValue()` | 取原始值 |
| `mc.getDescriptorMode()` | `VIEW` / `EDIT` / `SEARCH` / `CREATE` |
| `mc.getNmCommandBean()` | 取命令上下文 |
| `AttributeDataUtilityHelper.getColumnName(id, datum, mc)` | 设置列名 |
| `AttributeDataUtilityHelper.isInputRequired(mc)` | 是否必填 |

常用 GUIComponent：`Label` / `IconComponent` / `TextBox` / `TextArea` / `ComboBox` / `CheckBox` / `Date` / `UrlDisplayComponent` / `PickerInputComponent`。

注意：布局组件 id 常带 `IBA|` 前缀，代码比对内部名时需剥离。

表格/信息页链接要**浏览器新标签**：可用 `UrlDisplayComponent.setTarget("_blank")`（真锚点，优于菜单里硬扛 `popup`）。`windowType` 无 `_blank`、操作菜单方案见 [action-models.md](action-models.md)。

**改之前先查这个属性已经挂了什么**（含冲突）→ [debug-urls.md](debug-urls.md) 的 Property Report。

## Filter

见 [action-models.md](action-models.md)。挂在动作上，异常默认 HIDDEN。信息页的 Tab/内容显隐走 `UIComponentValidator`，见 [info-page.md](info-page.md)。

## ComponentBuilder（MVC 表/树）

`@ComponentBuilder({"组件id"})`：

- `buildComponentConfig`：列、多选、标签  
- `buildComponentData`：查询返回行  

用于 Netmarkets 信息页 / wizard / 弹窗表格。JSP 或动作通过组件 id 引用；列常再挂 DataUtility。

组件 id 全局唯一，与调用处一致。改完编译部署并重启（或按现场热部署约定）。

表格实例取用、行增删、`tableDataManager` 行内值保持等前端写法见 [frontend-js.md](frontend-js.md)。

### 注册：不止 custom.xml

组件注册清单在 `codebase/WEB-INF/MVCDispatcher-servlet.xml`：

```xml
<import resource="classpath:config/mvc/custom.xml"/>
<import resource="classpath:config/mvc/my-custom.xml"/>
```

**`config/mvc/custom.xml` 只是惯例，不是必经之路** —— 自建 xml 后 import 同样生效。在自己的 xml 里二选一：

```xml
<mvc:builder-scan base-package="com.example.mvc"/>       <!-- 扫包 -->
<bean class="com.example.mvc.XxxTableBuilder"/>           <!-- 或逐个登记 -->
```

包没登记就只在 `custom.xml` 里写类 = **组件扫不到，表现是组件 id 找不到**。排查见 [debug-urls.md](debug-urls.md)。

组件必须继承 `com.ptc.mvc.components.AbstractComponentBuilder` 系。config / data 可合并，也可按注解拆开：

```java
@ComponentBuilder(value = "my.table", type = ComponentBuilderType.CONFIG_ONLY)  // 只出 UI 配置
@ComponentBuilder(value = "my.table", type = ComponentBuilderType.DATA_ONLY)     // 只出数据
```

`buildComponentData` 里取上下文：`((JcaComponentParams) params).getHelperBean()` → `getNmCommandBean()` / `getRequest()`。

### 带查询条件的表格分页

无条件时分页往往正常；**带条件**后点下一页条件丢失、结果集乱跳，常见原因是分页请求**不再带首次查询参数**。

做法：

1. **首次查询**（点「查询」）：把条件写入 session（或等价服务端缓存），再查第一页。  
2. **分页链接**：识别非首次加载，从 session **取回同一套条件**再查。  
3. **进页 / 离页**清掉该缓存，避免串到别的用户操作或下次打开残留条件。

条件不要只靠 URL 隐式保留；与 DataSource 异步翻页叠加时，先保证同步路径条件一致，再核对本页 DataSourceMode 小节。

### 表格 / 树 的列级与行为 API

| 能力 | API |
|---|---|
| 客户端排序 | `ColumnConfig.setCompareJsFunction("js 函数名")` |
| 服务端预排序 | `ComponentResultProcessor.setPresorted(true)`（DataSource 异步时） |
| 隐藏列 | `ColumnConfig.setHidden(true)` |
| 仅传值不显示 | `ColumnConfig.setDataStoreOnly(true)` |
| 删除线行 | `JcaTableConfig.setStrikeThroughColumn(col)` |
| 不可选行 | `JcaTableConfig.setNonSelectableColumn(col)` |
| 表内查找 | `JcaTableConfig.setFindInTableMode(...)`，默认 `CLIENT_AND_SERVER` |
| 行数上限 | 继承 `AbstractJcaDataSourceComponentDataBuilder` 重写 `getComponentLimit(config, params)` |
| 工具栏 | `table.setActionModel("mvc_tables_toolbar")` |
| 树 | 实现 `TreeDataBuilderAsync` + 重写 `buildNodeData` + `TreeHandlerAdapter`（`getRootNodes` / `getNodes` 返回 `Map<parent, children>`） |

工具栏 actionModel 里的 `shortcut="true"` 控制该动作是否出现在表格上方的图标条；不写则只在 `Actions` 下拉里可见。

行数上限的默认值随版本变，以现场偏好项为准，勿写死数值。

### 多组件组合与直连

```java
MultiComponentConfig m = new MultiComponentConfig();
m.addComponent(propertyPanelConfig);
m.addNestedComponent("my.table");          // 复用另一个组件 id
m.setView("/custom/myView.jsp");
```

验证期可绕过 action 直连：`/Windchill/app/#ptc1/comp/<componentId>`，见 [debug-urls.md](debug-urls.md)。

### DataSourceMode 三模式（先选对再查异步机制）

枚举 `com.ptc.mvc.components.ds.DataSourceMode`：`ASYNCHRONOUS` / `SYNCHRONOUS` / `DISABLED`。  
`JcaTableConfig` **默认 ASYNCHRONOUS**。分支在 `AbstractDataSourceComponentDataBuilder.buildComponentData`（`wncWeb.jar`）。

| 模式 | 行为 | 何时用 |
|------|------|--------|
| **ASYNCHRONOUS** | 先空壳 + 注册 `DataSourceFuture`；前端二次 AJAX/`servlet/ds` 分块取数 | 默认；大数据量表格 |
| **SYNCHRONOUS** | 当前请求内联 `buildRawData`；有部分结果/异常反馈与后续数据源会话 | **业务表要一次请求拉全量**（防翻页丢行） |
| **DISABLED** | **同样内联取数**（≠ 空表）；无 202/203/错误反馈，异常直接上抛；`getComponentLimit` 固定约 `1000000` | 遗留/导出；导出与树内查找请求会被拦截器**强制**设为 DISABLED |

- **DISABLED ≠ 空表格**。业务要全量加载用 **SYNCHRONOUS**，不要用 DISABLED。
- 小数据量、不翻页时 SYNCHRONOUS 与 DISABLED 表现接近；差异在 limit、反馈与后续会话。
- 非 `DataSourceComponentConfig` 的组件，`getMode()` 默认按 DISABLED 走。

**同一请求内执行顺序（SYNCHRONOUS）：**

1. `buildComponentConfig`：列、顺序、每列 `dataUtilityId`、actionModel  
2. `buildComponentData`：**整表只调一次**，返回行 List  
3. 渲染：**行优先 × 列**调 `getDataValue`；同一 DU 挂两列 → 每行调两次  

要点：Builder 局部变量**不会**传给 DataUtility；每格自己重查 → 重操作须 `setModelData` 预取、静态/请求级缓存，或按列名守卫。  
`Ext.ux.grid.BufferView` 只影响 DOM 缓冲，**不影响**数据是否取回。

### 异步表格（DataSource 机制）

平台 JCA 表格「逐步出数 + Network 持续 `servlet/ds`」= `com.ptc.mvc.ds` DataSource，定制仓通常看不到实现。

- 异步：`JcaTableConfig.setDataSourceMode(DataSourceMode.ASYNCHRONOUS)` + `ComponentDataBuilderAsync`  
- 或服务端 `DataSourceSession.newAsyncDataSource(DataSourceTask, …)`；生产者必须 `close()` / `fail()`  
- 共享线程池参数：`DataSourceTaskPoolSize` 等；监控 MBean：`DataSourceMonitor`  
- Vue/独立 SPA 不要直接调 GWT-RPC `servlet/ds`，自建 REST 或留在 NetMarkets 走平台客户端  

详文（深挖层）：[`_async-table-datasource.md`](_async-table-datasource.md)。

## 查询条件区：wrapper tag + populator

自绘条件区用 wrapper tag（`.../taglib/wrappers`，prefix `w` / `wrap`）：

| 标签 | 说明 |
|---|---|
| `w:textBox` / `w:textArea` | 单行 / 多行输入 |
| `w:comboBox` | 下拉，值由 populator 提供 |
| `w:checkBox` | 复选 |
| `w:dateInputComponent` / `w:dateDisplayComponent` | 日期输入 / 展示 |
| `w:button` / `w:label` | 按钮 / 标签 |
| `w:suggestTextBox` | 输入联想，`serviceKey` 指向实现 `Suggestable` 的类 |

**wrapper tag 只渲染、不取数。** 需要动态值（如类型下拉）时，另写一个 populator：

1. 在 `codebase/WEB-INF/tlds/` 建 tld，注册自定义标签
2. 标签类继承 `SimpleTagSupport`，反射按 `name` 属性实例化 populator
3. populator 往 `JspContext.setAttribute(...)` 塞值，wrapper tag 用 `${...}` 取

条件区提交后重刷结果表：

```js
PTC.jca.table.Utils.reload("<componentId>", { 参数对象 }, true);
```

完整例子见 Carambola Tags 样例页（[debug-urls.md](debug-urls.md) 的 Reports 菜单 → Tags）。

## SoftType / IBA vs Persistable

见 [attributes-iba.md](attributes-iba.md)。布局组件 id 常带 `IBA|` 前缀，代码比对内部名时需剥离。
