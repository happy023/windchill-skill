# wc model：远程建模（wind-modeling）使用说明

> `wc model` 是可选功能，依赖独立仓库 [wind-modeling](https://gitee.com/happy0232/wind-modeling)，
> `wc model` 只做薄封装；原 modeling 脚本用法仍可独立使用，互不影响。
> 本文是完整说明；命令速览见 `skills/windchill-cli/SKILL.md` 的「远程建模」小节。

## 概述

- 建模机通常与日常 Windchill **profile 不是同一台**。连接信息在 `config.yaml` 顶层
  独立 `modeling` 段配置（**明文密码即可**，本地测试；`config.yaml` 已 gitignore），
  **不要**用日常 profile / keyring。
- **后续建议**：改读 wind-modeling 仓库的 `modeling.servers.yaml`（多机列表，与项目无关；
  外部工作台已用该文件），避免与日常 profile / 顶层单段双轨维护。
- 未安装 wind-modeling 时 `wc model` 会报错并提示安装。

## 安装

```bash
# wc：单二进制，构建后放进 PATH（DB feature 按需启用，见根 README）
cargo build --release --features oracle

# wind-modeling：独立工具，单独安装（见其仓库说明；wc model 运行时需要）
```

## config.yaml 示例

```yaml
modeling:
  host: 192.0.2.10       # 建模虚拟机
  user: modeler
  password: change-me       # 明文
  port: 22
  wt_home: /ptc/Windchill_11.0/Windchill
  # 建模机平台：linux / windows；不写则连接后自动探测（推荐不写）
  # os: windows
  # 建议用绝对路径，避免依赖 cwd；相对路径相对「执行 wc 时的当前目录」
  local_root: <本仓根>\.local\modeling\model   # 待上传的 *.java
  local_base: <本仓根>\.local\modeling\dist    # collect 下来的产物
```

## Windows 建模服务器

wind-modeling 同时支持 Linux 与 Windows 远程建模服务器，**默认自动探测平台**，
无需额外配置；也可在 `modeling` 段显式写 `os: windows` / `os: linux`。

Windows 服务器前提（OpenSSH Server 安装后即可，无需其它额外服务）：

1. 服务器已安装并启用 OpenSSH Server（`Add-WindowsCapability -Online -Name OpenSSH.Server*`），
   且能通过 `ssh user@host` 正常连接。**SSH 默认 shell 请保持 cmd.exe**（OpenSSH Server
   默认即是；本工具按 cmd 语法执行命令，若已改为 PowerShell / Git Bash / MSYS 请改回或自行验证）。
2. `wt_home` 写 Windows 上的 Windchill 安装目录，例如
   `wt_home: C:/ptc/Windchill_11.0/Windchill`（正斜杠即可，代码会转成反斜杠）。
3. 服务器需能执行 Windchill 建模：`windchill shell` 可用（`<WT_HOME>\bin\windchill.cmd`），
   ant 在 windchill shell 环境中可用。
4. 上传/下载走 SFTP（OpenSSH Server 自带 sftp-server），文件落在 Windows 路径下。

## 本地目录约定

```text
windchill-skill/.local/
  modeling/
    model/                 ← local_root（默认；上传暂存）
      BOPStructPicture.java   # 按「简单类名.java」平铺，不是包路径目录
    dist/                  ← local_base（默认；仅暂存，不算入仓）
      src/...
      src_gen/...
      codebase/.../*.ClassInfo.ser
      db/sql3/...
```

`-c` 必须写完整类名（FQCN），例如 `-c ext.acme.process.core.model.BOPStructPicture`；
上传时从 `local_root` 取 `BOPStructPicture.java`。

**建模机是公共的**：`modeling.local_base` 保持默认暂存即可，**不要**为某个项目永久改掉。
要把产物直接覆盖进当前项目仓时，用命令行参数（不改公共 config）：

```bash
wc model run -c ext.app.Foo \
  --local-root <本仓根>/.local/modeling/model \
  --local-base D:/path/to/当前项目/ACME \
  --yes
```

`local_base` 应是含 `src` / `src_gen` / `codebase` / `db` 的项目 Windchill 根。
当前项目与建模机是否同一套系统无关——收回目标始终是「当前项目仓」，不是「建模机 profile」。

## 命令

```bash
wc model show                              # 查看 modeling 环境（密码打码）

# 完整流程：prepare → upload → generate → collect
# 入仓：务必加 --local-base <项目根>
wc model run -c ext.acme.process.core.model.BOPStructPicture \
  --local-base D:/path/to/ACME --yes

# 也可分步
wc model prepare -c ext.app.Foo --yes
wc model upload  -c ext.app.Foo --yes      # 可用 --local-root 覆盖
wc model generate -c ext.app.Foo --yes
wc model collect -c ext.app.Foo --local-base D:/path/to/ACME --yes

# 多个类
wc model run -c ext.app.Foo -c ext.app.Bar --local-base D:/path/to/ACME --yes
```

写操作需 `--yes`。成功输出 JSON（含 `env.host` / `ok` / `step`）。
