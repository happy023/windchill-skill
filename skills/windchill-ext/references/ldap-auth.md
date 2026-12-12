# LDAP / 登录 / 主体（排障三角）

先分清三条路，再查 ACL：

```text
1) 前端认证（HTTP Server LDAP / 表单 / SSO）→ 得到用户名（REMOTE_USER 等）
2) 应用目录查询（Info*Engine JNDI adapter）→ 查用户/外部组属性
3) 业务主体（WTUser / UFID / 域）→ 组成员与权限引用
```

**Web 认证 LDAP ≠ JNDI 查询**，可指向同一目录，但是两套配置入口。

## 症状分流

| 现象 | 先查 |
|------|------|
| **无法登录** | Web Server / SSO 入口、凭据、输出用户名是否进到 Windchill |
| **能登但搜不到人 / 组** | JNDI adapter：端点、Base DN、过滤、属性映射、凭据映射 |
| **目录能查但主体 disconnected** | UFID（含 DN + 目录服务标识）、目录迁移后 DN 是否变；Participant / Principals Reconnect |
| **目录改了仍读旧值** | 主体缓存 / TTL（见 [persistence-cache.md](persistence-cache.md)） |

## SSO / API（版本有差）

- 浏览器 SSO：实例从 **SAML 或 OIDC** 择一（以目标版本文档为准，如 13.1.2）；IdP 断言/声明必须映射成与既有 Windchill 用户名一致的 `REMOTE_USER`。
- **WRS OAuth** 与浏览器 SSO **分开配**：能网页登录 ≠ API Bearer 已通。
- 12.1+：原生组/组织多在 DB；IE 适配器定义常在 `IEConf`（JSON），旧版可能在 LDAP 配置分支。

## 不要做的事

- 登录/用户问题先去改 ACL 或猜 `ext.*` ldapPicker（客制控件 ≠ 平台认证）。
- 未核对版本前，不要把 13 的 SAML/OIDC 步骤写成 10.2 实验室已验证路径。
