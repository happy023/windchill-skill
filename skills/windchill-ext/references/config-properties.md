# 配置属性体系（xconf → site.xconf → *.properties）

平台设置的分发模型与改法。日常只问「这个配置项改哪、怎么改、为什么不生效」时读本文。具体某属性怎么用见本目录各专题或现场档案。

## 分层模型

```text
<XCONF>.xconf（平台默认，随安装包发布）
   └─ declarations.xconf  ← 声明引用了哪些 XCONF
site.xconf              ← 站点设置，可引用其他 XCONF
   └─ xconfmanager -p    ← 根据平台声明和站点设置向 targetFile 传播
codebase/wt.properties、db/db.properties 等目标文件
```

对 XCONF 管理的属性，在声明层维护变更，然后核对生成文件和进程实际加载的值。

## `wt.properties`

`<Windchill>/codebase/wt.properties` —— 平台的**主配置属性文件**，标准 Java properties 格式，绝大多数设置在这里。它在 codebase 下，**客户端可下载**（这点决定了哪些配置适合放这：不含密钥）。有对应的一对一 XCONF：`codebase/wt.properties.xconf`。

敏感配置不放 codebase：`db.properties`（含数据库口令）在 `<Windchill>/db` 下，不下发客户端。

**各 properties 的职责边界**：本节讲的是**分发机制**（改哪、怎么生效）。具体某个 properties 装什么，看它自己的名字和平台文档——例如 `SearchableTypes.properties` 装的是"哪个客户端组件能搜哪些类型"的映射，`RuleConfigurableTypeAttribute.properties` 装的是"每种类型允许 OIR 配哪些属性"。这类**按类型登记的通用注册表**与持久化建模是平行的两件事：自定义建模类型要用它们，但平台类型、SoftType 同样要按自己的场景登记。

## 禁令

1. **XCONF 管理的 properties 通过 xconfmanager 修改。** 直接编辑目标文件会绕过声明层，后续传播或升级可能覆盖这些值。其他文件按对应组件的支持方式维护。
2. **下面 6 个 properties 不用 xconfmanager**（含不适合它的内容）：`associationRegistry` / `descendentRegistry` / `modelRegistry` / `moduleRegistry` / `moduleDir` / `debug`。`wt.properties` **不在**此列，可以用。
3. **改完不 `-p` 等于没改。** 值只落在 `site.xconf`；`-d`（describe）显示的是 **XCONF 里声明的值**，不代表已传播到目标 properties，别拿它当"已生效"的证据。

## 改法三选一

| 场景 | 做法 |
|------|------|
| 设置单个属性 | `xconfmanager -s <KEY>=<VALUE> -t codebase/wt.properties -p`（目标文件以属性声明为准）。向已声明的多值属性追加时用 `--add`。 |
| **一批属性** | **写自己的声明式 XCONF**：多个 `<Property name="…" overridable="true" targetFile="codebase/wt.properties" value="…"/>`，再 `xconfmanager -i <你的>.xconf -p` 装进 `declarations.xconf`。不要一条条 `-s` |
| 运行时 | JMX 的 **Properties MBean** 可查看/修改；改动同样落 `site.xconf` 再分发 |

CCD 项目则改 `configurations/xconf/custom.site.xconf`，走 CCD 的 deploy 分发。

**每次改动都会在 `<Windchill>/.xconf-backup/` 留备份**，文件名带 3 位序号（`site.000.xconf`、`site.001.xconf` …）。改崩了从这里回滚，比自己备份可靠。

## 高价值特例：`wt.db.maxBytesPerChar`

字符宽度 ↔ 数据库字节宽度的**换算因子**（默认 `1`）。

- 决定 DDL 脚本目录：值为 `3` 时用 `db/sql3/`，否则 `db/sql/`。
- 加长 Name / Number 时，"字符上限 × N = DB 列宽" 里的 N 就是它（例：120 字符 × 3 = `varchar2(360)`）。**不匹配就是 DDL 长度对不上**，这是扩列长最常见的对账失败点。
- `upgrademanager -cs`（CompareSchema）会**拿库表列宽反查这个值**，不一致直接抛 `CompareSchemaException`（内部方法 `verifyMaxBytesPerCharFactor`）。所以它错了，`-cs` 报告就不可信。
- 改它会影响**已生成脚本的路径**，确认值再动；具体取值以现场 `codebase/wt.properties` 为准。

扩列长整体流程见 [attribute-column-extend.md](attribute-column-extend.md)。

## 排障落点

| 症状 | 先查 |
|------|------|
| 改了没生效 | `site.xconf` 有没有 → 有没有 `-p` → 目标 properties 里值对不对 → 要不要重启 |
| 升级后配置丢了 | 是不是直接改了 properties（会被重新生成覆盖）→ 改回 `site.xconf` |
| `-d` 显示的值和实际不符 | `-d` 读 XCONF，不读目标文件；`-p` 后再以目标文件为准 |
| `CompareSchema` 报 `maxBytesPerChar` 相关异常 | `wt.db.maxBytesPerChar` 与库表实际列宽不符 |
| MethodServer 起不来 | 见 [ops-commands.md](ops-commands.md)（堆设置） |

生效通则见 [deploy-activation.md](deploy-activation.md)；命令速查见 [ops-commands.md](ops-commands.md)。

## 来源

- PTC 帮助中心《Windchill Configuration Properties》：分层模型、禁直接编辑、备份、`db.properties` 位置
- PTC 帮助中心《Manipulating Property Files》：黑名单 6 个、批量改写自有 XCONF + `xconfmanager -i`
- `CompareSchema` javadoc：`verifyMaxBytesPerCharFactor` / `TARGET_MAX_BYTES_PER_CHAR_STRING`
- PTC 社区：`xconfmanager -d` 显示的是 XCONF 值而非目标文件值
- 现场记录：`com.ptc.netmarkets.userSearch.maxCount`（用户搜索上限）、加长 WTPart / WTDocument 时按 `wt.db.maxBytesPerChar` 选 `db/sql3` 目录

属性名与取值**以现网 `codebase/wt.properties` 与 Property Report 为准**，本文不给具体合法值清单。
