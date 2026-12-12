# Windchill 异步表格与 DataSource 机制

> **深挖层**（`_` 前缀 = 非默认加载）：机制长文。Agent 日常走 [ui-components.md](ui-components.md)，仅在需要线程池/Reaper/GWT poll 细节时读本文。

> 来源整理：平台 jar（`wncWeb.jar` / `com.ptc.mvc.ds`）反编译 + PTC Help Center 11.2 英文 Data Sources / Monitor DataSources 章节。  
> 实务入口：[ui-components.md](ui-components.md)。

## 一句话结论

NetMarkets / JCA 表格「边查边出数、Network 里持续 `ds` 请求、部分请求没有行数据」= 平台 **DataSource（DS）** 机制，不是定制代码里的轮询。

- 后端：共享线程池里跑查询，往内存队列分块写入  
- 前端：GWT 客户端对 `servlet/ds` 做**链式自触发 poll**，直到 `TransmissionState.COMPLETED`  
- 结果集只在内存，超时由 Reaper 回收；**不是 DB paging**

名称勿混：`com.ptc.core.meta.common.DataSet` 是元模型集合接口，与表格 DataSource 无关。

---

## 机制概览

```text
页面请求 (JSP/Builder 渲染表格壳)
        │
        ▼
  返回首包 chunk（约 25 行，或空壳）
        │
        ▼
  前端 DataSourceRegistry 登记 pending id
        │
        │  GWT-RPC POST servlet/ds  poll(ids)
        ▼
  DefaultDataSource.pollInternal  ◄──── 内存 dataQueue ◄──── 查询线程 add / addDataOrBlock
        │
        ├── transmissionState != COMPLETED → 再次 poll
        └── CLOSED 且队列空 → COMPLETED → 停止轮询
```

### 关键类与端点

| 角色 | 类 / 端点 | 说明 |
|------|-----------|------|
| RPC 接口 | `com.ptc.mvc.ds.client.rpc.DataSourceService` | `@RemoteServiceRelativePath("servlet/ds")`，唯一方法 `poll(List ids)` |
| 前端入口 | `DataSourceRegistry` | `pendingDataSources` + `pollingOK` 单飞；链式 poll，非固定间隔定时器 |
| 内存缓冲 | `DefaultDataSource` | `dataQueue` + `TransmissionState` + 背压锁 |
| 会话门面 | `DataSourceSession` | `newAsyncDataSource` / `poll` / activate / deactivate / reap |
| 池与回收 | `DefaultDataSourceManager` | 任务池 + Reaper 单线程调度池（webapp Spring 单例） |

### 为什么「不是每次 ds 都有数据」

`pollInternal` 取行数 = `min(pollSize, dataQueueSize)`。查询慢时队列为空 → 返回 0 行 chunk（仍带 `transmissionState` 等状态）。

更精确的语义：poll **会在服务端阻塞一个时间窗**，超时才返回空块：

| 场景 | 默认超时 |
|------|----------|
| 请求的 id **全部**无 chunk | `AllEmptyPollingTimeout` = **15s** |
| 请求的 id **部分**有 chunk | `SomeEmptyPollingTimeout` = **50ms** |
| 异步 DS 等首块 | `InitialChunkPollingTimeout` = **50ms**（等不到先渲染空壳） |

因此 Network 里常看到「一个 ds 请求挂很久」——慢查询时 servlet 线程在等，最多约 15 秒。

### 首包故意很小

- 首次 poll：`firstPollSize`（`maxPollSize > 25` 时约为 `max(25, maxPollSize/40)`，常量 `DEFAULT_FIRST_POLL_SIZE = 25`）  
- 后续：`maxPollSize`（默认 **500**）  
→ 表格壳先出，再逐块长大。

### 何时停止

`TransmissionState`：`OPEN` → `CLOSED` → `COMPLETED`。  
`CLOSED` 且 `dataQueue` 空 → 置 `COMPLETED` → 前端从 pending 移除。  
生产者必须 `close()`（正常）或 `fail()`（异常），否则状态一直 `OPEN`，前端会无限轮询。

---

## 线程模型

### 全局共享两个池

`DefaultDataSourceManager`（webapp 单例 bean `dataSourceManager`）：

1. **DataSource Task Executor**：定长池 `core == max == DataSourceTaskPoolSize`，**无界** `LinkedBlockingQueue`，`allowCoreThreadTimeOut(true)`  
2. **DataSource Reaper Task**：单线程调度，按 `DataSourceTimeout` 回收空闲 DS  

所有用户、所有表格的查询任务进**同一个**任务池——不是每查询一线程、也不是每用户一池。

池满时不拒绝、只排队 → 表现常为「新开表格首包迟迟不来」；大查询会挤占槽位。

### 谁跑在哪

| 角色 | 线程 | 做什么 |
|------|------|--------|
| 生产者 | Task Executor 池 | `DataSourceTask.run(ds)`：查库 → `add` / `addDataOrBlock` → `close`/`fail` |
| 消费者 | Servlet 请求线程 | `servlet/ds` → `poll`，**不进**任务池 |
| 回收 | Reaper | 超时销毁内存 DS |

后台任务经 `MethodContextCallable`：带 MethodContext/事务；`HttpSession` 经 ThreadLocal 注入；session 用 `WeakReference`，会话没了任务作废（关页后查询可停）。

### 背压

`dataBlockingLimit ≈ ChunkBlockingLimit × MaxPollSize`。队列满时生产者 `await`，poll 取走后 `signalAll`——避免整表结果一次塞进内存。

---

## 三种取数模式（官方）

| 模式 | 行为要点 |
|------|----------|
| 同步 DS + 同步获取 | 一次取完再分块流；无空 chunk；首块到前组件不渲染 |
| 异步 DS + 同步获取 | **首块可无表格行**，但先渲染表格壳 |
| 异步 DS + 异步获取 | 边查库边流式渲染（`doInitialPoll=false` 时首包常为空状态块） |

树组件另有广度优先逐层加载（自 10.0）；另见 `TreeChildNodeFetchTimeout`（默认 180000 ms）。

与 DB paging 对比：DS 结果**只活在内存**，活到客户端把 chunk 要完（或超时）；不把大结果集持久化到库。

---

## 代码怎么用

### 路线 A：平台 MVC/JCA 表格（NetMarkets 内）

参考（平台示例，`wncWeb.jar` / Carambola）：

- `DataSourceASyncTableBuilderWithIETask`（异步）  
- `DataSourceSyncTableBuilderWithIETask`（同步流式）  

要点：

1. `JcaTableConfig.setDataSourceMode(DataSourceMode.ASYNCHRONOUS)`  
2. 实现 `ComponentDataBuilderAsync`，在 `buildComponentData` 里按异步 DS 灌数  
3. 平台 GWT 客户端自动接管 `servlet/ds` 轮询  

示例入口（Help）：Customization → Component Catalog → Table / Table - Async。  
相关示例类：`MvcTableBuilder`、`DataSourceASyncTableBuilder`、`AbstractCarambolaTableConfigBuilder` 等。

同步 `AbstractComponentBuilder` 默认**不会**走这套分块流；要渐进加载需按上面改造。

注入配置常见位置：`codebase/config/mvc/jca-mvc.xml`（属平台/部署侧，改前确认现网是否有定制副本）。

### 路线 B：服务端直接调 API（最小形态）

```java
HttpSession http = DataSourceHttpUtils.getHttpSession(); // 或 request.getSession()
DataSourceSession dsSession = DataSourceHttpUtils.getDataSourceSession(http);

DataSourceFuture future = dsSession.newAsyncDataSource(ds -> {
    try {
        // 查询逻辑：逐批写入
        ds.getInput().add(rows, ++chunkNo);  // 满则阻塞
        ds.getInput().close();               // 必须：否则永不 COMPLETED
    } catch (Exception e) {
        ds.getInput().fail();                // 必须：否则前端一直转
    }
} /*, DataSourceConfigParams 可调 maxPollSize/resultLimit 等 */);

DataChunk first = future.poll();
// 后续：dsSession.poll(List.of(dsSession.getDataSource(future.getId())))
// 直到 chunk.getTransmissionState() == COMPLETED
```

常用 API：

| API | 作用 |
|-----|------|
| `newAsyncDataSource(DataSourceTask, …)` | 提交到共享池，异步灌数 |
| `newDataSourceIfNecessary(…)` | 同步灌数，仍可分块推客户端 |
| `DataSourceInput.add` / `close` / `fail` / `addDataOrBlock` | 生产侧 |
| `DataSourceSession.poll` / `activate` / `deactivate` / `reapNow` | 消费与生命周期 |
| `DataSource.getDebuginfo()` | 排障（计数器、队列深度等） |

### 路线 C：Vue / 独立 SPA

`servlet/ds` 是 **GWT-RPC 私有协议**，外部前端不能直接调。

| 方案 | 做法 | 适用 |
|------|------|------|
| C1（推荐） | 自建 REST：POST 起任务拿 `taskId`，GET 拉增量 + `done`；执行用 ProcessingQueue 或自建 Executor，**勿占** DS 共享池 | 大数据量、独立 SPA |
| C2 | 服务端仍用 `DataSourceSession`，自建 token↔dsId，把 `DataChunk` 转 JSON | 想复用 DS 背压；注意 DS 绑 HttpSession / ServletContext，跨 webapp 未证实可复用 |
| C3 | 页面留在 NetMarkets，走路线 A | 前端不是 Vue |

---

## 配置参数与默认值

来源：`DefaultDataSourceConfig`（jar）与 Help「Monitoring Data Sources」MBean 配置表交叉印证。

| 参数 | 默认值 | 含义 |
|------|--------|------|
| `DataSourceTaskPoolSize` | 推断可能关联 DB 连接上限（兜底约 5，**未在源码直证**；以现网 MBean/xconf 为准） | 任务池最大线程数 |
| `DataSourceTaskPoolKeepAliveTime` | 15s | 空闲线程存活 |
| `DataSourceTimeout` | 60000 ms | 空闲 DS 保留时长，超时由 Reaper 回收 |
| `MaxPollSize` | 500 | 每次 poll 最大行数 |
| `PreferredMinPollSize` | 200 | 最小包偏好（影响是否再等数据） |
| `AllEmptyPollingTimeout` | 15s | 全部 id 无数据时 poll 阻塞上限 |
| `SomeEmptyPollingTimeout` | 50 ms | 部分 id 有数据时阻塞上限 |
| `InitialChunkPollingTimeout` | 50 ms | 异步首块等待 |
| `ChunkBlockingLimit` | 500（× MaxPollSize ≈ 队列条数上限） | 数据背压 |
| `FeedbackBlockingLimit` | 500 | 反馈队列背压 |
| `ResultLimit` | 100000 | 超限该 DS fail |
| `PreferredSerializationSize` | 100000 | 文档注明 currently not used |
| `TreeChildNodeFetchTimeout` | 180000 ms | 树子节点获取超时 |
| `PTC.jca.DataSourceRegistry.MAX_REQUESTS` | — | 客户端并发；文档曾注明不可配 |

现网核对示例：`xconfmanager` 查上述属性，或 jconsole 看 DataSourceMonitor。

---

## 运维与排障

### DataSourceMonitor MBean

路径：`jconsole` → MethodServerMain → `com.ptc` → `WebAppContexts` → `${WEBAPP_NAME}` → `Monitors` → **DataSourceMonitor**

- 指标：`ActiveDataSourceCount` / `TotalDataSourcesCreated` / `TotalDataSourcesDestroyed`  
- 操作：`cancelLongRunningDataSources(ms)` — 取消运行超过指定毫秒的 DS  

### 现场现象对照

| 现象 | 可能原因 |
|------|----------|
| 表格逐步出数 + 持续 `ds` | 正常 DS 流式加载 |
| 部分 `ds` 无行数据 | 队列空或仍在 `AllEmpty`/`SomeEmpty` 等待窗内 |
| 新表格首包极慢 | 任务池打满，任务在无界队列排队 |
| 关页后仍占资源 | 看 Timeout/Reaper；可 MBean cancel |
| 前端一直转圈 | 生产者未 `close()`/`fail()` |

日志可过滤线程名 `DataSource Task Executor`。排障还可看 `DataSource.getDebuginfo()` / `toString()` 中的 `dataCount`、`latchCount`、`chunkCounter` 等。

### 如何判断是平台 DS 还是定制 ExtJS

Network 中请求是否为 **POST `servlet/ds`**（GWT-RPC，body 为序列化的 DS id 列表）。定制 ExtJS `store`/`proxy` 一般不是这条 URL。

---

## 官方文档入口

本地 WHC 若只有中文「未本地化」占位页，需英文正文（如 11.2 `whc_en`）或联网版：

- [Data Sources](https://support.ptc.com/help/windchill/plus/r13.1.2.0/en/Windchill_Help_Center/customization/WCCG_UICust_MVC_Overview_DataSources.html)  
- [JCA Components](https://support.ptc.com/help/windchill/plus/r13.1.2.0/en/Windchill_Help_Center/customization/WCCG_UICust_MVC_Overview_JCA_Components.html)  
- Monitoring Data Sources（同 Overview 下 MonitorDataSources）  
- 示例：`JCATable_ExampleAsyncTable` / `JCATable_ExampleTableDataEnable` / `JCATable_ExampleInfoEngineAsync`  

注意：报表模板里的 ReportTemplate DataSource 与 MVC 表格 DataSource **不是同一套机制**。

---

## 结论分级备忘

**已确认（jar + 文档交叉）**

- webapp 单例共享任务池 + Reaper；生产者在池、poll 在 servlet 线程  
- 链式 poll、`COMPLETED` 才停；空包 + 服务端等待超时语义  
- `servlet/ds` = `DataSourceService.poll`  
- 上表默认值与 MBean 参数名  

**高概率**

- 官方三模式与 `doInitialPoll` 对应关系  
- 排序在客户端已有数据上做、后续 chunk 再插入（JCA 文档描述）  

**未证实 / 现网核对**

- `DataSourceTaskPoolSize` 默认是否等于 `MAX_DB_CONNECTIONS`  
- REST webapp 能否复用同一 `dataSourceSession` bean  
- 具体现场 xconf / MBean 当前值  
