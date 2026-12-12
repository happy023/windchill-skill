# skills（Agent Skill）

本仓两个 skill **保持独立**，安装源即本目录：

| skill | 职责 | 安装方式 |
|---|---|---|
| [`windchill-cli/`](windchill-cli/) | Windchill 服务器**远程操作**（`wc` CLI 用法、护栏规则、典型流程） | 拷贝 `SKILL.md` 到 agent skills 目录 |
| [`windchill-ext/`](windchill-ext/) | Windchill **二开扩展点选型 + 平台知识索引**（`references/` 决策层/深挖层） | codebrain pack（见根目录 [`codebrain.manifest.toml`](../codebrain.manifest.toml)） |

两 skill 通过 frontmatter `complements` 互相指向：操作服务器用 windchill-cli；
回答「改哪儿 / 为什么没生效」类二开问题用 windchill-ext；**结论依赖服务器是否已部署
/ 已注册**时两者同用（windchill-cli 负责核对运行时）。

`windchill-ext` 的 `references/` 分两层：

| 层 | 命名 | 进 `SKILL.md` 索引 | 什么时候读 |
|----|------|--------------------|------------|
| **决策层** | `action-models.md` | 是 | 日常。回答"改哪儿 / 为什么没生效" |
| **深挖层** | `_datatable-notes.md` | **否** | 决策层指向时。回答"全量清单 / 机制细节 / 版本出处" |

Agent 的注意力靠 `SKILL.md` 索引分配，所以**索引必须短**——深挖层不进索引，才不会干扰路由。
人工素材在本地 `materials/`（**不入库、不安装、Agent 不依赖**；`references/` 里禁止出现指向它的路径——那是 Agent 打不开的路牌）。

## 安装与同步

### windchill-cli

源：`skills/windchill-cli/SKILL.md`；已安装副本：
`C:\Users\<用户名>\.cursor\skills\windchill-cli\`（Cursor）与
`C:\Users\<用户名>\.claude\skills\windchill-cli\`（Claude）。
**改源后必须同步副本，源与各副本保持一致**：

```bash
cp skills/windchill-cli/SKILL.md ~/.cursor/skills/windchill-cli/SKILL.md
cp skills/windchill-cli/SKILL.md ~/.claude/skills/windchill-cli/SKILL.md
```

（通用方式：`cp -r skills/windchill-cli ~/.agents/skills/windchill-cli`；项目级同理放进项目 `.agents/skills/`。）

### windchill-ext

经 codebrain pack 全局安装（`pack_id = windchill-docs`；仅安装 skill，materials/ 不打包）：

```bash
codebrain --config <codebrain.toml> pack install --from <本仓根>
codebrain --config <codebrain.toml> pack update  --from <本仓根>
```

> **待验证**：`pack install` 是否递归打包 `references/` 下的子目录。当前深挖层用 `_` 前缀平铺放置，不依赖递归行为，规避了这个风险。

## 资料处理方法

拿到任何资料（PDF、课件、项目记录、别人的经验），走同一条漏斗，不用每次重新判断。

### 第 1 步：拆条目——不判断

切成**一条条能独立回答一个问题的内容**。

- 310 页 PDF → 约 50–200 条
- 一次排障记录 → 5–15 条

标准是"这条能不能单独成立"，**不是**"这条有没有用"。取舍是第 2 步的事。

### 第 2 步：逐条判定——只有一个问题

> **这条内容，在下次解决真实二开问题时会被用到吗？**

| 信号 | 去处 |
|------|------|
| 扩展点选型判断 | 决策层 |
| 改了不生效的排查落点 | 决策层 |
| 禁令（勿在某处这么做） | 决策层 |
| 必须按顺序的操作链 | 决策层 |
| 被反复问过的 | 决策层 |
| 有具体落点可指 | 决策层 |
| 环境 / 工具安装步骤 | `materials/` |
| 完整清单、全量表字典 | `materials/`，或深挖层（若被决策层引用） |
| 版本绑定的默认值 | `materials/` |
| 客户 / 项目特定代码、路径 | `materials/` |
| 一次性细节（联系人、内网地址、现场截图） | `materials/` |

**判不了 → `materials/`。它是安全的一侧。**

### 第 3 步：两边写法不同

| | 决策层 | `materials/` |
|---|---|---|
| 一条多长 | 1–5 行 | 任意 |
| 形态 | 结论 + 落点 + `来源: 文件 p页码` | 完整原文 / 长文 / 截图 |
| 语气 | 祈使句、给路径 | 说明文 |
| 重复 | 与已有条目重复 → **合并，不新增** | 可冗余 |

## 两条硬规矩

**1. 每条提炼带来源锚。**

`来源: -2 p44` 或 `来源: WC10 Customization-2 p44`。作用有两个：有人质疑时能翻回原文核对；平台升级后能扫出哪些结论可能过期。没有来源锚的条目，等于一句"看起来很确定的错话"。

**2. 写给人读。**

决策层的维护者是你自己。人读不了的文档，你也维护不了。用短句、给落点、标版本差异。

## 具体约束

- **禁止死链**：`references/` 里不出现任何指向 `materials/` 的路径。需要划边界就写"不在本 skill 内"，不要给路径。
- **索引只列决策层**：新增决策层文件必须同步 `SKILL.md` 的索引、需求→扩展点表、入口反查口诀，三处。
- **常量不写死**：具体数值、API 常量、配置合法值，以现场取证为准（`debug-urls.md` 给了取证入口）。
- **版本相关项标注**：课件 / 老版本文档的内容标出来源版本。

## 维护动作

只有两个：

1. 往 `windchill-ext/references/` 写（提炼后的通用规律）
2. 往 `materials/` 扔（其余，不维护）

没有第三个动作。
