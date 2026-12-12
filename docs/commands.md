# wc 命令清单与后台操作说明

每条命令列出：用法、后台实际做什么、验证点（判断是否"在正确干活"）。
除特别说明外，所有远程操作均通过 SSH 连接到 profile 对应的服务器执行。

## 初始化与 profile 管理

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc init <host>` | SSH 到服务器，自动探测 OS → WT_HOME → Windchill 版本 → `db/db.properties`，部署 Java helper 源码并远程编译，最后把结果写入本地 `config.yaml` 生成 profile。可用 `--project-root <目录>`（或当前目录有构建文件时自动）顺带生成 `project` 段与 `commands.build`；探测不到的项（`admin_user`/`debug`/`modeling`）留空模板并在输出 `pending` 列出 | 结束后 `wc profile show` 能看到 wt_home / 版本 / db 信息；`project` 段已生成或待手动补 |
| `wc profile add <host>` | 手工新增 profile（跳过探测，仅写 `config.yaml`） | `wc profile list` 中出现 |
| `wc profile list` | 纯本地读 `config.yaml`，列出所有 profile | — |
| `wc profile use <name>` | 纯本地，切换 `config.yaml` 的 `current` 字段 | 后续命令默认用该 profile |
| `wc profile show [name]` | 纯本地，显示 profile 详情（密码打码） | — |

## 服务器控制

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc server status` | 远程执行 `windchill status`，解析输出。Windows 上常只反映 ServerManager 统计（`start date` / `Number of servers launched`），**不能**单独作为 MethodServer 可服务依据 | 返回 `overall: running/stopped/unknown` |
| `wc server wait-ready` | 轮询最新 MethodServer log4j 日志，直到出现时间戳有效的 `MethodServer ready (in N secs)`。默认超时 900s、间隔 5s；`--accept-existing` 接受日志中已有 ready（确认当前已就绪） | `ready: true` + `ready_secs` / `file` / `line` |
| `wc server start` | 远程启动。**Windows**：默认 `--interactive`（`schtasks /it` 弹控制台，需 profile.password（向用户索要后写入）；`--no-interactive` 强制 headless 走 `wmic process call create` 脱离 SSH 会话跑 `windchill start`，否则进程随 SSH 断开被杀）；**Linux**：默认 headless。启动后**默认** `wait-ready`；`--no-wait` 退回短轮询 status（约 24s，不保证可服务） | `overall: running` 且含 `ready` 块（除非 `--no-wait`） |
| `wc server stop` | 远程执行 `windchill stop`（需 `--yes`） | 之后 `wc server status` 为 stopped/unknown |
| `wc server restart` | 远程 `windchill stop && start`（需 `--yes`）；Windows start 同样 wmic；默认同样 `wait-ready` | 先停后起，最终 `ready: true` |

## 配置与日志

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc config get <key>` | 远程执行 `xconfmanager -p <key>`（包在 WT_HOME 上下文中） | 返回属性当前值 |
| `wc config set <key> <value>` | 远程执行 `xconfmanager -s <key>=<value> -p`（需 `--yes`） | 返回修改前后的值 |
| `wc config add <key> <value> -t <path>` | 多值属性追加：`xconfmanager --add KEY=VALUE -t PATH -p`（需 `--yes`） | 返回 before/after |
| `wc config remove <key> <value> -t <path>` | 多值属性删除一项：`xconfmanager --remove KEY=VALUE -t PATH -p`（需 `--yes`） | 返回 before/after |
| `wc config read-file <path>` | 远程 `type`/`cat` 读配置文件（相对路径按 WT_HOME 解析，>1MB 拒绝） | 返回文件内容 |
| `wc which <类路径或FQCN>` | 远程 `windchill wt.util.jmx.Which <resource>`，定位 class 来自哪个 jar/目录 | `locations` 列表 |
| `wc info-report <类名>` | 远程 `infoReport <类名>`，在 `<WT_HOME>/temp` 生成模型属性↔列映射；列出匹配文件；`--read` 可读内容 | temp 中匹配文件 |
| `wc type list` | 经 helper 列出所有 Windchill 建模对象（className + tableName）。`--limit` 控制返回数（默认 100） | `models` 列表，含 className/tableName/simpleName |
| `wc type show <类名>` | 经 helper 查看模型完整详情：字段逻辑名、数据库列名、Java/SQL 类型、必填/索引/唯一、长度、父类 | `attributes` 列表，每个字段的完整元数据 |
| `wc type data <类名>` | 经 helper 自动定位表名后 JDBC 查询模型数据。`--where` SQL 条件、`--limit` 行数（默认 50） | `rows` 列表，BLOB 标记为 [BLOB] |
| `wc type attr-add <类型> <属性> -t <类型> -d <名称>` | 构造最小化 LoadFileSet XML，上传并执行 `windchill wt.load.LoadFileSet` 增量添加属性。`--iba/--hard` 控制软/硬属性，`--admin-user` 指定管理员（默认 profile.admin_user），管理员密码用 `--password` 向用户索要后传入。`-d` 为类型属性显示名；IBA 全局可重用属性自动加 `(逻辑名)` | 导入成功/失败，exitCode + stdout/stderr |
| `wc type attr-add-api <类型> <属性> -t <类型> -d <名称>` | 经 helper 在 MethodServer 内调 LWC API（IBA 池 + `TypeDefinitionManager.updateTypeDef`）。与 `attr-add` **独立**，失败不回退。显示名拆分同上。**默认单值属性**，`--multi-value` 切换为多值（可存多个值）。开发细节与踩坑见 [type-attr-add-api.md](./type-attr-add-api.md) | `ok: true`，`displayName` 为类型侧，`ibaDisplayName` 为全局侧，`multiValue` 为单/多值，`method` 为 TypeDefinitionLoader / TypeDefinitionManager |
| `wc model show` | 显示 config.yaml 顶层 ``modeling`` 环境（与日常 profile 分离；密码打码） | — |
| `wc model prepare\|upload\|generate\|collect\|run` | 可选依赖 [wind-modeling](https://gitee.com/happy0232/wind-modeling)：用 **modeling 段明文账号** SSH 调远端建模（`-c` 指定类）。需 `pip install 'windchill-cli[modeling]'` | `ok: true` |
| `wc logs tail <component>` | 远程读组件日志末尾（methodserver/background/servermanager/tomcat），支持 `--grep` 远端过滤 | 返回日志行 |
| `wc logs search <pattern> [component...]` | 跨组件搜索：远端 `grep -E` / PowerShell `Select-String` 只回读末尾 `--window-bytes`（默认 1MB）并保留最后 `--lines` 条命中，`--since` 再按行首时间戳卡时间窗（`now-30m` / `2026-10-17 10:00`）。`--context N` 带回每条命中后续的堆栈行，`--ignore-case` 忽略大小写，`--drop-untimestamped` 丢弃无时间戳的行（默认保留，堆栈续行没有时间戳），`--fail-on-empty` 让无命中时退出码为 1。显式指定但解析不到的组件报错，缺省轮到的组件只记 `skipped` | `matches.<组件>.lines` + `total`；无命中时 `hint` 提示放宽 `--since` 或增大 `--window-bytes` |
| `wc logs download [component...]` | SFTP 下载组件最近日志到本地（methodserver/background 智能匹配最新 log4j 文件），缺省下载全部预设组件，可 `--tail N` 只取末尾 N 行、`--previous` 取上一次进程日志、`-o` 指定目录（默认 `./wc-logs/<profile>`）。只读操作无需 `--yes` | `files` 清单（远端路径 + 本地路径 + 大小 + 修改时间），本地路径可直接在 IDE 打开 |

## 部署与构建

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc deploy <文件或目录...>` | SFTP 上传到 `<WT_HOME>/<deploy_dir>/<相对路径>`。**必须显式指定路径**（可多个文件/目录）。相对路径以 `project.root` 为基准；目录递归上传并保持结构；`.jar`/`.class` 自动加 `codebase/` 前缀（已有则不重复）；`--target` 指定部署目录内的路径；`--strip N` 去掉前 N 层 | 返回每个文件的远端路径 |
| `wc build` | SSH 到远端，在 `<WT_HOME>/<deploy_dir>` 下执行 `profile.commands.build`（当前为 `ant jc`）。Windows 通过管道把 `cd` + 构建命令 + `exit` 喂给 windchill shell 非交互执行；Linux 走交互式 windchill shell | `ok: true` + `BUILD SUCCESSFUL` |
| `wc verify` | 执行 profile `project.verify` 配置的验证步骤（如 status 检查、日志 grep） | 全部步骤通过 |
| `wc publish <路径...>` | 编排：`deploy`（**必须显式路径，可多个**）→ `build` → `server restart`（Windows 默认 `--interactive`）；可 `--skip-deploy/--skip-build/--skip-restart` | 全流程 ok |
| `wc jar` | 上传临时 ant 脚本，经 windchill shell 执行，把 `<WT_HOME>/codebase` 下全部 `**/*.class` 打成 jar，SFTP 下载到本地；默认清理远端临时文件。路径：`-o` > `project.codebase_jar` > `{project.root}/dist/codebase.jar` | 本地 jar 存在且 `ok: true`；可用 `--keep-remote` 保留远端临时文件 |
| `wc download <远端路径> [本地路径]` | SFTP 从服务器下载单个文件到本地（**只读操作，无需 `--yes`**）。远端路径：绝对路径原样使用、相对路径按 WT_HOME 解析；本地路径：缺省为当前目录 + 远端文件名，若为已存在目录或以 `/`/`\` 结尾则作为目录 | 返回 `{ok, remote, local, size_bytes, duration_ms}` |
| `wc fs ls [path]` | SFTP 列远端目录一层（缺省 WT_HOME）；返回 name/kind/size/mtime；`--limit` 默认 2000 | `entries` 列表，目录在前 |
| `wc fs stat [path]` | SFTP 查看路径元数据 | `kind` / `size` / `mtime` |
| `wc fs download <远端> [本地]` | 同 `wc download`（只读，无需 `--yes`） | `{ok, remote, local, size_bytes}` |
| `wc fs upload <本地> <远端>` | SFTP 上传单文件到任意远端路径（可覆盖；**需 `--yes`**，protected 另需 `--force`）。远端为目录时保留本地文件名。通用替换用此命令；走 deploy 约定仍用 `wc deploy` | `{ok, local, remote, size_bytes}` |
| `wc fs diff <本地>` | **只读，无需 `--yes`**。比对本地文件/目录与远端：远端路径缺省按 `wc deploy` 的映射规则推导（与 deploy 共用 `fs.plan_remote_path`，两者结论必然一致），`--remote` 可显式指定。`--mode size\|mtime\|hash`（默认 size）：size 只比字节数；mtime 额外比修改时间（容差 2s）；hash 在 size 一致后再算 sha256，超过 `--hash-limit`（默认 20MB）退化为按 size 判定并标 `hash_skipped`，远端用 `sha256sum`/`certutil` 计算。`--target`/`--strip` 与 `wc deploy` 同义，`--ignore` 跳过路径含指定子串的文件，`--include-same` 把一致项也列出 | `counts.{only_local,only_remote,differ,same,unhashed}`；`only_local` + `differ` = 需要重新上传的，`only_remote` = 只在远端存在的；`ok: true` 表示两侧一致 |

## 远程命令透传

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc shell "<cmd>"` | 把命令包进 WT_HOME 上下文（设 WT_HOME、bin 加入 PATH、cd 到 WT_HOME）后经 SSH 执行，原样返回 stdout/stderr/exit_code。匹配危险词（rm/stop 等）需 `--yes` | exit_code 与远端一致 |

## 数据库（只读）

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc db query "<sql>"` | **本地**用 profile.db 信息直连数据库（Oracle 用 instantclient / SQL Server 用 pymssql），只允许 SELECT/WITH，强制 LIMIT 护栏 | 返回 columns/rows |
| `wc db tables [pattern]` | 本地直连，按 LIKE 模式列表（Oracle `all_tables` / SQL Server `information_schema`） | 返回表名列表 |
| `wc relation pull [--tables <pat>] [--owner <schema>] [-o <dir>] [--skip-edges] [--skip-flex]` | 本地直连数据字典生成**对象关系词典**（markdown）：引用对按列名约定配对（`CLASSNAMEKEYXn`↔`IDA3Xn`），边用 `DISTINCT classnamekey` 聚合解析（不采样），flex 属性↔列取 `LWCCOLUMNALLOCATION`；产物为 `README.md`（索引+局限声明）、`relations.md`（边清单）、每表一个 `<TABLE>.md`，缺省落在 `./wc-relation/<profile>/`；JSON 摘要到 stdout，进度行到 stderr。生成 SQL 全部过 sqlguard 只读校验 | 摘要含 tables/columns/ref_pairs/edges_resolved/flex_mapped；产物文件存在且边链接可跳转 |

## REST 接口（HTTP）

走 HTTP 而非 SSH，是 SSH + helper 之外的第三条业务通道：不需要在服务器上编译
Java，也不依赖 MethodServer 重启就能调 Windchill 的 REST 服务。
配置在 profile 的 `rest` 段（全部可省略，缺省 `base_url` 为 `http://<host>:8080/Windchill`）：

```yaml
rest:
  base_url: http://pdm.example.com:8080/Windchill   # 缺省 http://<host>:8080/Windchill
  auth: basic                 # none | basic | oauth2
  user: wcadmin               # basic / oauth2 的用户名
  client_id: ""               # oauth2 可信应用 client id
  client_secret: ""           # oauth2 client secret；留空则复用 REST 密码
  scope: ""                   # oauth2 scope，留空 = 可信应用默认
  verify_ssl: false
  timeout: 30
  use_proxy: false            # 缺省绕过系统代理（见下）
```

`base_url` **不写端口就走 80** —— Windchill 默认 servlet 端口是 8080，但大量部署在前面挂了
IIS/Apache 实际监听 80。端口不对时 `wc rest ping` 会直接报"连接被拒绝"并在 hint 里给出改法。

`use_proxy` 缺省 `false`，**刻意绕过系统代理**：本机常配着 `HTTP_PROXY` / Clash 之类的代理，
而 Windchill 服务器通常是内网直连。走代理有两个害处——内网地址可能根本路由不通（表现为代理
返回 502，掩盖真实的 connection refused），以及 `Authorization` 头会被代理看到，等于把 Basic
凭据交出去。确实需要经过代理时才显式打开。

REST 密码写入 profile.rest.password（`wc profile set --rest-password`，向用户索要）。

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc rest ping` | 探测端点可达性与认证状态。`auth: basic/none` 时 `GET <base>/` 看状态码；`auth: oauth2` 时真跑一遍 `POST <base>/oauth2/token`（password grant）验证凭据确实可用 | `ok` / `reachable` / `authenticated` / `password_source`；401/403、404、5xx 各给对应 `hint` |
| `wc rest token` | 仅 oauth2：换一次 token 并输出**脱敏**摘要（`token_preview` 首 6 + 尾 4，完整 token 绝不落日志）；非 oauth2 时提示改用 `wc rest ping` | `checked: true` + `token.expires_in` |
| `wc rest request <METHOD> <path>` | 通用请求。路径相对 `base_url`；已含上下文前缀（`/Windchill/...`）不会重复拼接，完整 URL 必须与 base_url 同源（协议、主机、有效端口一致），不能内嵌凭据。3xx 原样返回，不自动跟随跳转。`-q/--query k=v`、`-H/--header K=v`、`--data`（JSON）、`--form k=v`、`--in-file`（`-` 读 stdin）可组合，`--content-type` 覆盖推断值，`-o` 保存完整响应体字节，不重新格式化 JSON。标准输出仅预览前 200000 个字符，截断时附带 `truncated: true`。响应体超过 64 MiB 或读取失败时报错，保留原文件。`GET/HEAD/OPTIONS/TRACE` 免确认，其余方法**需 `--yes`**（protected 另需 `--force`）。非 2xx 不抛错，带状态码与错误体返回并以退出码 1 结束 | `{status, body, body_kind(json/form/text/empty), ok}`；响应体按 Content-Type 自动解析，oAuth2 额外回 `token` 摘要 |

## Windchill API 调用（经服务端 helper）

helper 是部署在服务器 `<WT_HOME>/src/ext/wccli/` 的 Java 程序，经 windchill shell 启动后获得完整 Windchill classpath，再通过 RemoteMethodServer 在 MethodServer 内执行。

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc api call <类.静态方法>` | 让 helper 反射调用 public static 方法（未知方法需 `--yes`） | 返回方法返回值 JSON |
| `wc api invoke <目标>` | 反射调用实例方法（如 `Helper.service.xxx`）（需 `--yes`） | 返回调用结果 |
| `wc api describe <类名>` | 只读探测：列出类的 public 方法/字段签名 | 返回签名列表 |
| `wc test run <类名> [-- args]` | 让 helper 执行该类的 main 方法，`--` 后参数原样传给 main（需 `--yes`） | 返回 main 输出 |

## helper 与凭据

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc helper status` | 检查远端 helper 版本一致性并 ping 自测（`--local` 跳过 RemoteMethodServer 转发） | 版本 current + ping ok |
| `wc helper redeploy` | 强制重新部署 helper：上传 Java 源码 → 用服务器自带 JDK + Windchill classpath 远程编译 → ping 自测（需 `--yes`） | 编译成功 + ping ok |
| helper 内置子命令 | helper 还支持 `type-list`/`type-show`/`type-data`（由 `wc type` 包装调用），在 Windchill classpath 内直接获取建模对象元数据 | 经 `wc type` 命令使用 |

## 项目约定

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc project show` | 纯本地，显示当前 profile 的项目约定（构建命令、部署、验证等） | — |
| `wc project init` | 探测构建文件，往 profile 的 `project` 段写入约定模板（纯本地配置） | `wc project show` 可见 |

## 调试与热部署

| 命令 | 后台操作 | 验证点 |
|------|----------|--------|
| `wc debug probe` | 解析 `MethodServer.debug.args` 的 JDWP 端口，检查远端监听和本机到目标的 TCP 连通性，并对照 profile `debug.servers` | `hot_deploy_ready`、`client_probe` |
| `wc debug list` | 纯本地，列出 profile `debug.servers` 配置的 JDWP 连接点（不探测远端） | — |
| `wc debug compile <java>` | 上传单个 Java 源码到远端临时目录，用 Windchill classpath 远程编译，把 `.class` 拉回本地 | 编译通过 |
| `wc debug hot-deploy <java>` | 远程编译后，通过 JDWP 连到运行中的 MethodServer JVM，用热替换替换已加载的类（无需重启） | 替换成功，新代码立即生效 |

说明：JDWP 端口以服务器属性为准（知识库示例常见 9000/9001），**不是** 8787。用户要求热部署时先 `probe`；未 ready 不要擅自全量重启。
