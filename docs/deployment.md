# 部署说明：哪些在本地执行，哪些在服务器执行

## 一句话结论

**所有安装（编译产物 `wc` 二进制）都只发生在你本地的 AI agent 机器上；Windchill 服务器上不安装任何软件、不需要外网。** 服务器上只新增 helper 源码/版本文件和编译后的 class：`<WT_HOME>/src/ext/wccli/` 与 `<WT_HOME>/codebase/ext/wccli/*.class`。

## 角色分工

| | 本地机器（跑 AI agent 的机器） | Windchill 服务器（远程/虚拟机） |
|---|---|---|
| 安装什么 | `wc` 单二进制（`cargo build --release --locked` 产出，可选 `--features oracle` / `mssql`）；启用 `oracle` feature 时另需 Oracle Instant Client | **什么都不装** |
| 执行什么 | `wc` 全部命令、AI agent 读取 SKILL.md | 只执行 CLI 通过 SSH 发来的命令：`windchill` shell、xconfmanager、`javac`（仅 helper 部署时一次）、`tail`/`grep` 等 |
| 需要什么网络 | 能 SSH 到服务器（22 端口）；用 `wc db` 时还需能直连数据库端口 | **无需外网**，只需开 SSH |
| 配置文件 | `~/.windchill-skill/config.yaml`（`wc init` 自动生成，可用 `WC_CONFIG` 覆盖） | 无 |

## 完整流程

```
本地: cargo build --release --locked            # 只做这一次，全部逻辑在本地；产物 target/release/wc(.exe)
本地: wc init <服务器地址> --user <账号> [--password <明文> | --key <私钥路径>]
        ├─ SSH 连服务器（本地发起）
        ├─ 自动探测 OS / WT_HOME / 版本 / db.properties（都是 SSH 远程只读命令）
        └─ 自动部署 helper:
             本地取出内嵌在二进制里的 Java 源码（WcHelper.java / WcReflect.java / WcJson.java /
             WcUtil.java / WcTypeAttr.java / WcTypeQuery.java，经 include_dir 内嵌）
             → SFTP 上传到服务器 <WT_HOME>/src/ext/wccli/
             → SSH 执行服务器自带的 javac，编译到 codebase/
             → SSH 执行 ping 自测
本地: wc server status / wc db query / wc api call ...    # 正常使用，全部从本地发起
```

之后每次 `wc api` / `wc test` 调用前，CLI 自动比对服务器上 helper 的源码 hash 与本地内置版本，不一致就自动重新上传编译。若 MethodServer 已加载旧版 helper class，需重启 MethodServer 才能加载新字节码。

## 为什么是"上传源码 + 服务器编译"，而不是本地打好 class 传上去

字节码版本必须 ≤ 服务器 JDK 版本。老 Windchill 自带 JDK 1.7，而你本地很可能是 JDK 17/21+——**现代 JDK 无法编译出 1.7 的字节码**（JDK 20+ 连 `-source 7` 都移除了），本地预编译的 class 传上去会直接 `UnsupportedClassVersionError`。所以兼容性最好的方式是：传 `.java` 源文件（几 KB），用服务器自己的 javac 编译。这也是一次性的、纯离线的。helper 源码本身保持 JDK 7 语法（不用 lambda / stream）。

编译命令按顺序挑选 javac：Windchill 自带 JDK（`<WT_HOME>/../Java`）→ 系统 `JAVA_HOME` → `PATH` 里的 `javac`。都不可用时可以用 profile 的 `commands["helper.compile"]` 覆盖整条编译命令，或手工在有同版本 JDK 的机器上编译后把 class 放进 `<WT_HOME>/codebase/`。

## 通信机制：本地与服务器怎么交互

只有一种外部通道：**本地 `wc` 通过 SSH 协议连接服务器（默认 22 端口）**——执行命令（stdout/stderr/退出码返回）、SFTP 上传下载文件。`wc api`/`wc test` 启动 helper 后，helper 会在非 MethodServer 环境中通过 Windchill 自带的 RemoteMethodServer 回调到 MethodServer 上下文执行。`wc db` 与 `wc rest` 是例外：分别从本地直连数据库端口 / HTTP 端口，不经过 SSH。

### Windows 服务器：开启自带的 OpenSSH Server

Windows Server 2019+ / Windows 10 1809+ 自带 OpenSSH Server（系统可选功能，不是第三方软件）。在服务器上以管理员 PowerShell 执行一次：

```powershell
# 安装（系统自带组件，离线环境下也可用安装介质启用）
Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0

# 启动并设为开机自启
Start-Service sshd
Set-Service sshd -StartupType Automatic

# 确认防火墙 22 端口已放行（安装时通常自动加规则）
Get-NetFirewallRule -Name *ssh*
```

之后在本机验证 `ssh <账号>@<服务器>` 能登录（密码或密钥均可，建议配密钥免密），再跑 `wc init` 即可。`wc init` 会自动识别远端是 Windows，后续命令自动按 Windows 适配（`where` 代替 `which`、日志用 PowerShell `Get-Content -Tail` 等），无需额外配置。

### 老版本 Windows（Server 2012 R2 / 2016 等无内置 OpenSSH）

两个选择：

1. 安装 Win32-OpenSSH（微软官方维护的移植版，msi 包，可从有网的机器拷贝过去离线安装）
2. 实在无法开 SSH 的环境：WinRM 通道在设计文档中列为备选，当前版本未实现，如有需要可以提需求加上

### 注意事项

- SSH 登录用的 Windows 账号需要对 `<WT_HOME>` 有读写权限（helper 部署、deploy 上传需要），建议直接用安装/运维 Windchill 的那个账号
- 登录后默认 shell 是 cmd；如果服务器改过默认 shell（如改为 PowerShell），`wc init` 探测不受影响，但个别透传命令语法可能有差异，可用 `wc shell` 先验证
- 找不到可用的 javac（见上节探测顺序）时，用 profile 的 `commands["helper.compile"]` 指定 Windchill 自带 JDK 的完整路径（如 `D:\ptc\Windchill_12.0\Java\bin\javac.exe`）

## 网络需求清单（离线环境核对用）

- **必需**：本地 → 服务器 SSH（默认 22 端口）。所有管理/功能操作都走这一条通道
- **仅 `wc db` 需要**：本地 → 数据库端口（Oracle 1521 / SQL Server 1433）。数据库连接信息由 `wc init` 从服务器 db.properties 自动读取，不用手工配置。如果数据库只对服务器本机开放、本地直连不通，暂时可用 `wc shell` 在服务器上执行查询替代（SSH 隧道转发列为后续增强项）
- **仅 `wc rest` 需要**：本地 → Windchill HTTP/REST 端口（默认 8080，或反代的 80/443）
- **服务器侧**：无任何外网需求，不需要访问 PyPI/Maven

## 卸载

- 本地：删除 `wc` 二进制，按需删除 `~/.windchill-skill/config.yaml`
- 服务器：删除 `<WT_HOME>/src/ext/wccli/` 和 `<WT_HOME>/codebase/ext/wccli/`（`WcHelper*.class` 等）
