# 按需配置 Windchill CLI

先运行 `wc init` 或参考[配置示例](../config.example.yaml)。默认文件是 `~/.windchill-skill/config.yaml`，用 `wc profile path` 确认实际路径。`current` 指定默认环境，可用 `wc profile use dev` 切换。

以下片段都放在 `profiles.dev` 下，与 `host` 同级。只复制用到的部分。保存时保留生效的默认值，省略未设置的私钥路径、版本、管理员和空配置块。已有字段直接修改，不要重复添加。

## SSH 与写操作

| 设置 | 何时填写 |
| --- | --- |
| `port` | SSH 端口，默认 22 |
| `key_path` | 使用私钥时填本机私钥路径，优先于密码。用 `wc profile set --clear-key` 清除 |
| `auth: password` | 必须提供当次 `--ssh-password` 时。未指定私钥和认证方式时，先用当次密码，没有密码才尝试 SSH Agent |
| `protected: true` | 对受保护的写操作要求同时传入 `--yes --force`。默认关闭 |

SSH 密码不从 YAML 读取。使用私钥无需另写 `auth: key`。Helper 状态在执行时检查，无需手填。旧的 `helper` 和 `project.restart` 不再生效。

## 部署、构建与验证

```yaml
deploy_dir: deploy           # 相对 wt_home，默认 deploy
java_encoding: gbk           # 热部署编译编码
admin_user: wcadmin          # 需要站点管理员的操作
commands:
  build: ant jc              # 按项目实际构建命令修改
project:
  root: D:/projects/example
  codebase_jar: D:/projects/example/dist/codebase.jar
  verify:
    - type: status
    - type: log
      component: methodserver
      grep: ERROR|Exception
      lines: 100
```

## 数据库与 REST

只在使用相应功能时填写。密码和 OAuth 客户端密钥可能以明文保存在本机，请限制文件读取权限，不要提交或分享。POSIX 上由 CLI 写入时自动设为 600；Windows 不自动改 ACL，请自行把 `~/.windchill-skill/config.yaml` 限制为当前用户可读。

```yaml
db:
  type: oracle                # oracle 或 mssql
  url: jdbc:oracle:thin:@//db.example.com:1521/wind
  user: windchill
  password: "替换为数据库密码"
  # oracle_lib_dir: D:/oracle/instantclient_19_x
rest:
  base_url: https://windchill-dev.example.com/Windchill
  auth: basic                 # none、basic 或 oauth2，与 SSH 认证独立
  user: wcadmin
  password: "替换为 REST 密码"
  verify_ssl: true
  # client_id: "OAuth 应用 ID"
  # client_secret: "OAuth 应用密钥"
  # scope: "授权范围"
```

## 热部署调试

先用 `wc debug probe` 确认实际 JDWP 端口。示例中的端口仅供演示。

```yaml
debug:
  servers:
    - name: methodserver
      host: windchill-dev.example.com
      port: 9000
```
