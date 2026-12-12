---
name: windchill-skill
description: Windchill 二次开发与远程运维助手。提供扩展点选型、持久化模型、IBA、工作流及权限等开发知识，并通过 wc CLI 支持服务器状态检查、日志分析、代码部署、编译、调试、API 调用和只读数据库查询。
---

# Windchill 开发与运维

根据任务读取同目录下的指南。两份指南均已内置，文中 windchill-ext 和 windchill-cli 分别指下列开发指南和操作指南，无需另装这两个 Skill。

- 设计、开发、平台机制与扩展点选型，先读[开发指南](windchill-ext.md)，再按索引查阅 references 中的相关资料。
- 实机验证、部署、日志和故障排查，先读[操作指南](windchill-cli.md)，遵守其中的确认规则。
- 代码已修改但未生效时，结合两份指南区分本地实现与远端部署状态。

纯知识问答无需连接服务器。远程操作需要另装 [Windchill CLI](https://github.com/happy023/windchill-skill)，先确认使用的是该项目的 wc，避免误用系统同名工具。
