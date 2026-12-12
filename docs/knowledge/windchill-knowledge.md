# Windchill 业务知识与排障速查

> 来源：
> - `learning-notes/windchill/Windchill知识.md`
> - `learning-notes/windchill/Windchill问题处理经验.md`
> - `learning-notes/windchill/Windchill常用命令.md`
> - `learning-notes/windchill/Windchill - 远程调试配置-windchill-remote-debug.md`
> - `learning-notes/windchill/Widnchill开发规范.md`
> - `learning-notes/windchill/用于收集Windchill开发依赖jar包的ant脚本-windchill-jar-collect.md`
> 用途：业务流程开发、Java 代码片段、运维排障的背景知识速查。
> 远程操作类命令的自动化执行优先用 `wc`（见 `skills/windchill-cli/SKILL.md`），本表保留原生命令作背景参考。

## 流程（Workflow）开发知识

### WorkItem 与 Activity 的关系

- 流程中**一个节点就是一个 Activity**；
- 节点有多个处理用户时，**每个用户对应一个 WorkItem**；
- **最后一个 WorkItem 完成，Activity 才完成**；
- 节点上的"转变（transition）"在每个用户都执行完时才执行；
- 并行任务可单独驳回。
- 库表：`WorkItem.IDA3A4` → **`WfAssignedActivity`**（不是 ECA）；PBO 的 `VR:…:id` = **版本分支 id**（`BRANCHIDITERATIONINFO`）。详见 `skills/windchill-ext/references/workflow-basics.md`。

### 流程任务设置变量值但界面不展示

原因：只更新了 Activity 的 Context，没有更新 WorkItem。需要**更新到 WorkItem 才生效**（Windchill 10.2 实测，其他版本未验证）：

```java
WorkItem workItem = (WorkItem) ToolUtils.getObjectByOid(wiOid);

WTPrincipalReference wfOwner = workItem.getOwnership().getOwner();
WTPrincipal currUser = SessionHelper.manager.getPrincipal();
if (!wfOwner.getPrincipal().equals(currUser)) {
    throw new WTException(String.format("当前任务仅允许用户“%s”操作", wfOwner.getDisplayName()));
}
WfActivity wfAct = (WfActivity) workItem.getSource().getObject();
// 先从工作项中取 Context
ProcessData activityData = workItem.getContext();
if (activityData == null) {
    // 没有再从活动中取
    activityData = wfAct.getContext();
}
activityData.setValue(inputUrlName, inputUrl);
workItem.setContext(activityData);
PersistenceHelper.manager.save(workItem);
```

### 流程定时器超时自动转给管理员

防止定时器在后台一直循环：当循环达到一定次数时转给管理员处理（Windchill 中配置流程定时器的超时/循环上限）。

### 流程 Bug 经验

- 错误处理流程**没有给处理人**时，流程会在报错表达式与错误处理活动间**无限循环**——配置错误处理活动时必须确保有可用处理人。
- 排查报错时可留意异常信息中的**错误信息资料编号**，有助于定位报错位置。

## 对象关系知识

### 参考关系 vs 说明关系（以部件-文档为例）

- **参考关系**：部件永远和文档的 **Master** 关联。
- **说明关系**：
  - 升级部件或文档，两者始终以**最新版本**关联；
  - 升级大版本后，若在大版本之后检出键入文档，部件仍关联**旧的**文档。

### 签审包 / 更改单与部件的关系

- **签审包**：关联到具体**小版本**（与基线类似）——要按部件取签审包需遍历每个小版本尝试获取。
- **更改单**：关联 **VR（Version/修订版本，即大版本）**；工作流 PBO 的 VR id 在活体中等于 **branch id**（与受影响对象表仍钉 iteration-PK 可并存）。

### 其他注意点

- **ECA 添加改后对象**：必须是**最新版本**，否则加不进去且**不会报错**。
- **修订版本**：注意是否使用了"最新已发布版本"修订，否则产生报错提示。
- **QuerySpec 屏蔽子类型查询**：`qs.setDescendantQuery(false)`（默认会查子类型）。
- **后台线程没有用户上下文**（语言、时区等）：
  - 后台线程处理时间要考虑时差问题；
  - 前台线程处理时间不需要，格式化时也不需要 +8 小时。
- **工序检出会导致工艺计划检出**：由首选项配置控制。
- **`VersionControlHelper.service.allIterationsOf()`**：返回对象所有迭代；若对象从 Product 共享到 Project 并执行过 Convert to PDM Check Out，也会返回属于 Project 的一次性版本。

## 常用 Java 代码片段

### 获取全局枚举值列表（与类型属性管理器排序一致）

```java
public static Map<String, String> getEnumEntriesSorted(String enumName) throws Exception {
    Map<String, String> entryValues = new LinkedHashMap<String, String>();
    EnumerationDefinitionReadView edrv = TypeDefinitionServiceHelper.service.getEnumDefView(enumName);
    if (edrv != null) {
        LWCEnumerationEntryValuesFactory eevf = new LWCEnumerationEntryValuesFactory();
        EnumeratedSet set = edrv.getEnumeratedSet(Locale.CHINA);
        Object[] elements = set.getElements();
        for (Object element : elements) {
            LWCEnumerationEntryIdentifier eei = (LWCEnumerationEntryIdentifier) element;
            String entryName = eei.getKey().toString();
            String entryDisplay = eevf.get(eei, Locale.CHINA).getDisplay();
            entryValues.put(entryName, entryDisplay);
        }
    }
    return entryValues;
}
```

### 拉模组合索引写法（@GenAsPersistable）

```java
@GenAsPersistable(superClass = WTObject.class, interfaces = Externalizable.class, properties = {
    @GeneratedProperty(name = "productSerial", type = String.class, javaDoc = "产品系列",
            constraints = @PropertyConstraints(upperLimit = 50, required = false)),
    // ... 其他属性
    @GeneratedProperty(name = "orderNumber", type = String.class, javaDoc = "订货号",
            columnProperties = @ColumnProperties(index = true),
            constraints = @PropertyConstraints(upperLimit = 50, required = false))
},
// 组合索引写法
tableProperties = @TableProperties(
        compositeIndex1 = "+ orderNumber + epg + ffc + partNumber + amount",
        tableName = "CmBomEffectivity",
        oracleTableSize = com.ptc.windchill.annotations.metadata.OracleTableSize.LARGE
))
public class CmBomEffectivity extends _CmBomEffectivity {
```

### 单独打开 Windchill 内部页签

```java
NmAction action = NmActionServiceHelper.service.getAction("<菜单类型>", "<菜单名>");
```
用 `getAction` 获取页面路径；直接打开无样式时，把该地址包在可独立打开的父页面中（父页面引入 Windchill 页面依赖）。

## 部署与命令速查（原生命令）

| 场景 | 命令 | wc 对应 |
|---|---|---|
| 编译/复制代码到 codebase | `ant dev` | `wc build` |
| 修改了 rb 资源文件（如 RoleRB.rbInfo） | `ant rb i_MakeJar` | — |
| 修改了拉模配置文件 | `ant model` | `wc model` |
| 修改了 xconf 配置文件 | `ant xconf` | `wc config` |
| 查看枚举 | `enumCustomize` | — |
| 查找类加载来源（重复/冲突） | `windchill wt.util.jmx.Which <类相对路径>` 例：`wt.util.jmx.Which org/apache/poi/ss/usermodel/Cell.class` | `wc which` |
| 查看模型属性↔数据库列名 | `infoReport wt.epm.EPMDocument`（报告在 `Windchill\temp`） | `wc info-report` |
| xconfmanager 增删属性 | `xconfmanager --add KEY=VALUE -t PATH -p` / `--remove ...` | `wc config add/remove` |
| 修改后立即生效 | `xconfmanager -pF` | `wc config` + 重启 |

> `rb i_MakeJar` 各自用途不完全清楚，凡是修改 rbinfo 格式资源文件就执行这两个。

### 拉模步骤（原生命令，windchill shell 内）

1. 模型文件放入虚拟机并编译：`ant -f bin/tools.xml class -Dclass.includes=ext/cirpoint/mpm/task/model/*`
   → 在 `src_gen` 下生成 `_*.java`，编译后放到 codebase 对应目录。
2. 模型 SQL 编译：`ant -f bin/tools.xml sql_script -Dgen.input=ext.cirpoint.mpm.task.model.*`
   → 在 `db/sql3/ext/...` 下生成 SQL 文件，放到 codebase 对应目录。

（自动化建模用 `wc model run -c <FQCN> --yes`。）

### Linux 手动启动 Windchill（按序）

```shell
# 1. Oracle
su - oracle && lsnrctl start && sqlplus /nolog
conn / as sysdba
startup
# 2. HTTP
su - root && cd /ptc/Windchill_11.0/HTTPServer/bin && ./apachectl start
# 3. DS
cd /ptc/Windchill_11.0/WindchillDS/server/bin && ./start-ds
# 4. MethodServer
cd /ptc/Windchill_11.0/Windchill/bin && ./windchill shell && cd .. && windchill start
```

## 排障速查

| 现象 | 处理 |
|---|---|
| JVM 崩溃内存转储文件 | 位于 windchill 启动目录（如 deploy 目录） |
| 无法启动 - 内存设置过大 | 修改 `codebase/wt.properties`：`wt.manager.maxHeap=8000→2000`、`wt.manager.minHeap=2000→1000`、`wt.method.maxHeap=8000→2000`、`wt.method.minHeap=2000→1000` |
| 虚拟机卡顿（缓存不足） | `xconfmanager -s wt.cache.size.TypeDefinitionCache2=2000 -t codebase/wt.properties -p`（常用：`StructEnumAttTemplateCache`、`EnumerationDefinitionCache`、`TypeDefinitionCache2`、`IBADefViewManager$IBADefViewCache`）；分域与禁直写见 `skills/windchill-ext/references/persistence-cache.md` |
| Keyword / 全局搜索无结果 | 规则→索引队列→Builder→Solr→ACL；Keyword 无 DB 回退。见 `skills/windchill-ext/references/index-search-solr.md` |
| 登录失败 / 能登查不到人 / disconnected | 认证入口 ≠ JNDI ≠ WTUser/UFID。见 `skills/windchill-ext/references/ldap-auth.md` |
| 类重复/冲突 | `windchill wt.util.jmx.Which <类路径>` 定位加载来源 |
| 定位代码问题 | 开启 Windchill 自己的日志 / 远程调试 / 异常信息资料编号 |
| 复现生产慢导致的问题 | 在代码中加 sleep 模拟慢环境 |
| 后台线程上下文缺失 | 见上文"后台线程没有用户上下文" |

### 设置 Windchill DEBUG 日志

方法 1（运行时，Windchill Shell）：
```shell
windchill wt.util.jmx.SetLogLevel -ms wt.fv DEBUG
windchill wt.util.jmx.SetLogLevel -resetAll   # 恢复
```

方法 2（持久，改 `codebase/WEB-INF/log4jMethodServer.properties`）：
- Windchill ≥ 12.0.2.0：`logger.MyVaultingDebugLogger.name=ext` + `logger.MyVaultingDebugLogger.level=DEBUG`（名称任意但两行一致且唯一）；
- Windchill ≤ 12.0.1.0：`log4j.logger.wt.fv=DEBUG`；
- 等至少 3 分钟生效，或重启立即生效。

## 远程调试（JDWP）配置

Windchill 开发环境一般在虚拟机，本地 IDE 通过远程调试断点/hotswap。**限制**：多 MethodServer（如 BackgroundMethodServer）会端口冲突；可先启动后动态加 `wt.manager.cmd.MethodServer.debug.args`，或暂时关闭 BackgroundMethodServer。

**端口不是固定的 8787。** `wc` profile / 旧示例里的 8787 只是占位。现场以
`MethodServer.debug.args` → 对应 `param.N` 的 `address=` 为准（下文示例常用 9000/9001）。
用 `wc debug probe` 从服务器读属性并探测是否在听；再把解析出的 port 写入
`debug.servers` 后执行 `wc debug hot-deploy`。用户要求热部署时，不要因 8787 未监听就断定 JDWP 未开并全量重启。

在 `site.xconf` 中添加（推荐，随后 `xconfmanager -p`）：

**Windchill 12（JDK11）**——address 配域名有时无效，改成 IP 即可：
```xml
<Property name="wt.manager.cmd.MethodServer.param.15" overridable="true"
    targetFile="codebase/wt.properties"
    value="-agentlib:jdwp=transport=dt_socket,address=pdm.example.com:9000,server=y,suspend=n"/>
<Property name="wt.manager.cmd.BackgroundMethodServer.param.15" overridable="true"
    targetFile="codebase/wt.properties"
    value="-agentlib:jdwp=transport=dt_socket,address=pdm.example.com:9001,server=y,suspend=n"/>
<Property name="wt.manager.cmd.MethodServer.debug.args" overridable="true"
    targetFile="codebase/wt.properties" value="{15}"/>
```

**Windchill 11**——address 不需要主机名：
```xml
<Property name="wt.manager.cmd.MethodServer.param.15" overridable="true"
    targetFile="codebase/wt.properties"
    value="-agentlib:jdwp=transport=dt_socket,address=9000,server=y,suspend=n"/>
<Property name="wt.manager.cmd.BackgroundMethodServer.param.15" overridable="true"
    targetFile="codebase/wt.properties"
    value="-agentlib:jdwp=transport=dt_socket,address=9001,server=y,suspend=n"/>
<Property name="wt.manager.cmd.MethodServer.debug.args" overridable="true"
    targetFile="codebase/wt.properties" value="{15}"/>
```

步骤：配置 → `xconfmanager -p` 后重启（虚拟机挂起恢复后需重启才能连上）→ IDEA 配置 Remote JVM Debug（host + port 9000）。

普通 Java 程序调试模式示例：`java -agentlib:jdwp=transport=dt_socket,address=5990,server=y,suspend=n -jar CADWorker.jar`

## 开发环境准备（新虚拟机）

1. 配置 hosts。
2. 配置 Tomcat 热加载，部署 jsp 立即生效。
3. 用 ant 脚本收集开发/编译依赖 jar（见 `用于收集Windchill开发依赖jar包的ant脚本`——在服务器执行 build.xml，把 `lib/*.jar`、`codebase/*.jar`、`codebase/WEB-INF/lib/*.jar`、`srclib` 下 annotations 等复制到本地 dist 作依赖；缺包时对照 MethodServer 启动日志确认）。
4. 配置远程调试（见上节）。
5. 服务器开 FTP（如 WingFtpServer），本地用 WinScp 自动同步 `codebase/netmarkets/jsp/ext/...` 目录（js 立即生效，java 手动同步）。

## 开发规范要点

> **硬性约束见 [windchill-dev-standards.md](windchill-dev-standards.md)**（异常处理 / javadoc / 提前返回 / 简洁不过度设计 / 高内聚低耦合 / 事务 try-finally / 严谨不猜测 / 不打补丁 / 日志 / 业务含义命名 / StringUtils 判空 / getNumber·getName·getLifeCycleState 非 null / Link 不判关联端 null / ConfigSpec 视图父子回退 / 集合优先泛型 / 遍历优先 foreach），可整体拷贝到目标项目。

- 全局枚举管理：明确存放位置、命名规则、是否考虑重用性。
- 类型属性管理、流程、代码分别规划。
- 代码方法/类注释中写完整的方案/设计描述。
