# 常用运维命令（平台）

给人在维护窗口执行的命令骨架；Agent 用于**提示该查什么命令**，不代替现场操作。示例路径勿当现网真实路径。

## 运行时角色（查日志 / 队列前先定位）

```text
浏览器 ──HTTP──▶ HTTPD ──AJP──▶ MethodServer 内嵌 Tomcat（业务 + 可选 Help）
RMI 客户端 ──▶ ServerManager（启动/监控/路由/缓存传播）──▶ MethodServer(s)
业务 DB / POM 只在 MethodServer JVM；队列常在 Background MS 或同 JVM 的队列线程
```

- **`windchill status` / 粗 status ≠ MethodServer 可服务**；以日志 `MethodServer ready` 为准（见下节；CLI 用 `wc server wait-ready`）。
- 异步/索引/邮件不跑：先确认条目在哪个**队列**、队列挂在哪个 **BG/MS**，再去该进程日志；集群下可能被其他节点领取。
- SM 小堆常驻，不管业务 JDBC；「只重启了 SM」解决不了 MS 内缓存/队列问题。缓存观测：Server Status → Cache Statistics（见 [persistence-cache.md](persistence-cache.md)）。
- **集群重启顺序（WC12 尤甚）**：先确认**所有节点全部停止成功**，再开始启动。节点交错停/启时，客制 **SoftType / 属性显示名**可能变成内部名或英文（RB/类型缓存未对齐）。排障先核对是否全停再启，再查 RB / 类型加载。

## 模型 / 列信息

```text
infoReport <类全名>
# 例：infoReport wt.doc.WTDocumentMaster
# 报告常见于 <Windchill>/temp/
```

用于核对属性 `UPPER_LIMIT`、列映射等。加长建模列流程见 [attribute-column-extend.md](attribute-column-extend.md)。

## 枚举

```text
enumCustomize
```

## 类从哪加载（冲突排查）

```text
windchill wt.util.jmx.Which <类相对路径>
# 例：windchill wt.util.jmx.Which org/apache/poi/ss/usermodel/Cell.class
```

## xconf

```text
xconfmanager --add <KEY>=<VALUE> -t <相对codebase的目标文件> -p
xconfmanager --remove <KEY>=<VALUE> -t <目标文件> -p
xconfmanager -p          # 仅传播
xconfmanager -pF         # 强制传播（现场约定）
```

优先改 `site.xconf` 再 `-p`，避免直接长期改生成后的 `wt.properties`。生效通则见 [deploy-activation.md](deploy-activation.md)；**配置分层模型、禁直接编辑 properties、黑名单、批量改法见 [config-properties.md](config-properties.md)**。

## 拉模（`@GenAsPersistable`）

典型顺序（包名以本仓模型为准）：

1. 模型源就位  
2. `ant -f bin/tools.xml class -Dclass.includes=<模型路径通配>`  
   产出：编译 class + 生成的 `_Xxx` 基类 + `ClassInfo.ser` 元数据，都落到 `codebase`
3. `ant -f bin/tools.xml sql_script -Dgen.input=<模型包>`  
   产出：`db/sql<3>/<pkg>/create_Xxx_Table.sql`、`create_Xxx_Index.sql`、包级 `Make_pkg_*_Table.sql` / `_Index.sql`
4. 在库中执行生成的 DDL（维护窗口）  
5. 合并注册表（见下）  
6. 部署 `src` + `src_gen`，重启  

**参数名别混**：`class` 收 `-Dclass.includes=`（**反斜杠**路径），`sql_script` 收 `-Dgen.input=`（**点号**通配）。

扩列长用 `custom_column`，见 [attribute-column-extend.md](attribute-column-extend.md)。建模能力与索引语法见 [persistence-modeling.md](persistence-modeling.md)。

## 注册表合并（`modelRegistry` / `associationRegistry` / `descendentRegistry`）

这三个 properties **手工维护 + 工具合并**，直接覆盖会丢别人的条目：

```text
ant -f <WT_HOME>/bin/tools.xml registry_merge ^
  -Dregistry_merge.adds=<本地新增目录> ^
  -Dregistry_merge.removes=<本地删除目录>
```

案例仓做法：先把服务器侧三个 registry 备份到 `<WT_HOME>/temp/model_registry/backup`，再把本地版本拷进 `reg_adds` / `reg_removes`，最后跑 `registry_merge`。

> 这三个文件**不在** `xconfmanager` 适用范围内（同 `moduleRegistry` / `debug.properties`），必须用 `registry_merge` —— 见 [config-properties.md](config-properties.md)。

## 堆设置过大导致起不来

`codebase/wt.properties` 中堆设置偏大时，Method Server 可能直接起不来 / JVM 崩溃：

```properties
wt.manager.maxHeap / wt.manager.minHeap   # ServerManager
wt.method.maxHeap  / wt.method.minHeap    # MethodServer
```

先改小（如 8000→2000、2000→1000）验证能否启动，再谈调优；改法优先写 `site.xconf` 再 `-p`。  
JVM 崩溃 dump（`hs_err_pid*.log`）落在**启动目录**，不是 temp。

## 启动慢：分段诊断（别只看总时长）

统一计时终点为 **`MethodServer ready (in xxx secs)`**；ServerManager 进程起来、端口在监听都不算就绪。

```text
Starting services → Services started   慢：DB / LDAP / Solr / 许可证 / 自定义服务
WaitUntilStarted → Servlet engine ready 慢：Tomcat JAR 扫描 / JSP / Spring Web 初始化
ready 之后页面才慢                   → 不再算启动慢，转 HTTP/SQL/缓存/队列/页面代码
```

方法：同机同配置建冷启动基线（≥2 次以区分 OS 文件缓存）→ 每 3–5s 采 CPU/内存/磁盘时序 → JFR 找 CPU 调用栈 → 定位具体 jar → 单变量 A/B。**一轮只改一项**，否则收益无法归因。

JFR（须与 Windchill 同一 OS 账号）：

```powershell
jcmd -l
jcmd <PID> JFR.start name=startup settings=profile filename=C:\temp\MethodServer-startup.jfr
jcmd <PID> JFR.stop name=startup
jfr summary C:\temp\MethodServer-startup.jfr
jfr print --events jdk.ExecutionSample C:\temp\MethodServer-startup.jfr
```

**已知有效修复**：内嵌 Tomcat 扫 `WEB-INF/lib` 时，会对条目数多 / Manifest 大 / **已签名**的 jar 触发签名验证，显著拖慢 `Servlet engine main`。确认该 jar 无 Servlet/TLD/`web-fragment.xml`/`ServletContainerInitializer`/WebServiceProvider 后，在**两个**文件追加跳过模式（`tomcat/conf/catalina.properties` 与 `tomcat/instances/instance-8010/conf/catalina.properties`）：

```properties
tomcat.util.scan.StandardJarScanFilter.jarsToSkip=xom-*.jar,\
aspose-cad-*.jar
```

只影响 Web 组件发现，不影响业务代码正常 `import` 该 jar 里的类。

## 平台 class / jar 位置与本地依赖

| 位置 | 内容 |
|------|------|
| `<WT_HOME>/codebase` | 平台**类文件**（非 jar）；整目录打成 `codebase.jar` 供反编译/查引用 |
| `<WT_HOME>/codebase/WEB-INF/lib` | Web 应用依赖 |
| `<WT_HOME>/lib` | 主体依赖 jar |
| `<WT_HOME>/srclib` | 注解等编译期 jar（`srclib/tool/`、`srclib/wnc/WtAsmAgent.jar` 单独取） |
| `<WT_HOME>/tomcat` | 内嵌 Tomcat（`conf/`、`instances/instance-8010/`） |

本地编译缺依赖时：在服务器任意目录放 `build.xml`，`<jar basedir="${WT_HOME}/codebase" includes="**/*.class">` + `<copy>` 上述各目录 jar 到 `dist`，跑 `ant` 后拷回本地。**注意同名 jar**（`srclib/annotations.jar` 与 `srclib/tool/Annotations.jar`）需重命名。快速判依赖集：**看 MethodServer 启动日志里实际加载的包**。

远程核对用 `wc which <类路径>.class`、`wc jar -o <out>`（服务端 ant 打全部 class）；
DataUtility / Filter 等服务**按 selector 名反查注册类**用 `wc datautility <名称>`（解析 service.properties）。

## 常见构建动作（开发机）

| 场景 | 说明 |
|------|------|
| 编译 / 拷到 codebase | 看当前仓 `build.xml` 的开发部署 target（名称因项目而异） |
| 改了 `*.rbInfo` | 跑项目的资源/RB 相关 target，再部署 |
| 改了 xconf | 项目 ant xconf 目标，或 `xconfmanager -p` |
| 拉模 | 见上一节 `bin/tools.xml` |

## 远程调试（要点）

- MethodServer：`wt.manager.cmd.MethodServer.debug.args`（JDWP，写入 `site.xconf` 后 `xconfmanager -p`）  
- **端口以属性 `address=` 为准**，不是 8787；`wc debug probe` 可读属性并探测监听
- 多 MethodServer / BackgroundMethodServer 时注意**调试端口冲突**；可先起服务再只给 MethodServer 配 debug 并重启 MS  
- 热替换有限制（不能随意增方法/改签名）；用户要热部署时勿因猜错端口就全量重启

带截图的运维长文（JFR 分析、远程调试实操、rehost）在本仓 `materials/ops/`，属人工档案，不进 skill。
