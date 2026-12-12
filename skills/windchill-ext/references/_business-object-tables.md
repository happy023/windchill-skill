# 业务对象表字典（培训课件）

> **深挖层**（`_` 前缀 = 非默认加载）。Agent 日常走 [oid-query.md](oid-query.md)（库表列通则与排障落点）；仅在**要写 SQL 需要查具体表名列**时才读本文。

来源：培训课件《Windchill 数据库表介绍》（WC10 基础培训课件，未标版本）。列名大小写与截断按平台惯例统一为大写，**以现网元数据为准**。

## 这份字典的三条结构规律

| 规律 | 含义 |
|------|------|
| **业务对象 = 两张表** | `Xxx`（迭代表：版本、状态、生命周期）+ `XxxMaster`（身份表：编号、名称）。靠迭代表 `IDA3MASTERREFERENCE` ↔ Master 表 `IDA2A2` 关联 |
| **关系 = 一张 Link 表** | `IDA2A2` + `IDA3A5`（RoleA 端）+ `IDA3B5`（RoleB 端）。A 端多为具体版本、B 端多为 Master（例外见 [object-relations.md](object-relations.md)） |
| **属性 = Definition + Value 成对** | 按值类型分表：`StringDefinition`/`StringValue`、`IntegerDefinition`/`IntegerValue` …。详见 [attributes-iba.md](attributes-iba.md) |

## 一、业务对象表

### 部件（p3）

| 表 | 列 | 含义 |
|----|----|------|
| `WTPartMaster` | `IDA2A2` | 唯一标识 |
| | `WTPARTNUMBER` | 部件编号 |
| | `NAME` | 部件名称 |
| | `IDA3CONTAINERREFERENCE` | 所属容器 |
| | `IDA3ORGANIZATIONREFERENCE` | 所属组织 |
| `WTPart` | `IDA2A2` | 唯一标识（OR） |
| | `IDA3MASTERREFERENCE` | → `WTPartMaster.IDA2A2` |
| | `STATESTATE` | 生命周期状态 |
| | `IDA3A5STATE` | 生命周期状态模板 |
| | `VERSIONIDA2VERSIONINFO` | 大版本 ※ |
| | `ITERATIONIDA2ITERATIONINFO` | 大版本子对象 ※ |
| | `UPDATECOUNTA2` | 小版本 ※（课件未列） |
| | `LATESTITERATIONINFO` | 是否最新迭代，1 = 是 |
| | `BRANCHIDITERATIONINFO` | 大版本标识（VR） ※ |
| | `IDA3B2FOLDERINGINFO` | 存储文件夹 |
| | `IDA3CONTAINERREFERENCE` | 所属容器 |
| | `IDA2TYPEDEFINITIONREFERENCE` | → `WTTypeDefinition.IDA2A2` |
| | `IDA3ORGANIZATIONREFERENCE` | 所属组织 |
| | `IDA3VIEW` | 部件视图 |

※ = 课件描述有误或不准，见末节「课件存疑项」。

### 文档（p5）

| 表 | 列 | 含义 |
|----|----|------|
| `WTDocumentMaster` | `IDA2A2` | 唯一标识 |
| | `WTDOCUMENTNUMBER` | 文档编号 |
| | `NAME` | 文档名称 |
| | `IDA3CONTAINERREFERENCE` | 所属容器 |
| | `IDA3ORGANIZATIONREFERENCE` | 所属组织 |
| `WTDocument` | `IDA2A2` | 唯一标识（OR） |
| | `IDA3MASTERREFERENCE` | → `WTDocumentMaster.IDA2A2` |
| | `STATESTATE` / `IDA3A5STATE` | 生命周期状态 / 状态模板 |
| | `VERSIONIDA2VERSIONINFO` / `ITERATIONIDA2ITERATIONINFO` | 版本列 ※ |
| | `LATESTITERATIONINFO` | 是否最新迭代，1 = 是 |
| | `BRANCHIDITERATIONINFO` | 大版本标识（VR） ※ |
| | `IDA3B2FOLDERINGINFO` / `NAMEB2FOLDERINGINFO` | 存储文件夹 / 文件夹名称 |
| | `IDA3CONTAINERREFERENCE` / `IDA3ORGANIZATIONREFERENCE` | 所属容器 / 所属组织 |
| | `IDA2TYPEDEFINITIONREFERENCE` | → `WTTypeDefinition.IDA2A2` |
| | `DESCRIPTION` | 文档描述 |
| | `IDA3FORMAT` | 数据文件格式 |

### EPM（CAD）文档（p7）

| 表 | 列 | 含义 |
|----|----|------|
| `EPMDocumentMaster` | `IDA2A2` | 唯一标识 |
| | `WTDOCUMENTNUMBER` | 文档编号（沿用 DocumentMaster 命名） |
| | `NAME` | 文档名称 |
| | `CADNAME` | CAD 名称 |
| | `AUTHORINGAPPLICATION` | 创建工具（PROE / CATIAV5 …） |
| | `IDA3CONTAINERREFERENCE` / `IDA3ORGANIZATIONREFERENCE` | 所属容器 / 所属组织 |
| `EPMDocument` | `IDA2A2` / `IDA3MASTERREFERENCE` | 唯一标识（OR） / → Master |
| | `STATESTATE` / `IDA3A5STATE` | 生命周期状态 / 状态模板 |
| | `VERSIONIDA2VERSIONINFO` / `ITERATIONIDA2ITERATIONINFO` | 版本列 ※ |
| | `LATESTITERATIONINFO` / `BRANCHIDITERATIONINFO` | 最新迭代 / 大版本标识 ※ |
| | `IDA3B2FOLDERINGINFO` / `NAMEB2FOLDERINGINFO` | 存储文件夹 / 文件夹名称 |
| | `DESCRIPTION` / `IDA3FORMAT` | 文档描述 / 数据文件格式 |

> 排障价值：`AUTHORINGAPPLICATION` 是"这份 CAD 是用什么工具建的"的直接落点——CAD 解析失败先看这一列，别急着怀疑模型服务。

### 变更请求 / 通告 / 活动（p8 / p9 / p10）

三张表的列结构完全同构，只换表名与编号列：

| 业务 | Master 表 | 迭代表 | 编号列（在 Master 上） |
|------|-----------|--------|----------------------|
| 变更请求（ECR） | `WTChangeRequest2Master` | `WTChangeRequest2` | `WTCHGREQUESTNUMBER` |
| 变更通告（ECN） | `WTChangeOrder2Master` | `WTChangeOrder2` | `WTCHGORDERNUMBER` |
| 变更活动（ECA） | `WTChangeActivity2Master` | `WTChangeActivity2` | `WTCHGACTIVITYNUMBER` |

| 列（迭代表） | 含义 |
|-------------|------|
| `IDA2A2` | 唯一标识 |
| `IDA3MASTERREFERENCE` | → 对应 Master 表 `IDA2A2` |
| `STATESTATE` / `IDA3A5STATE` | 生命周期状态 / 状态模板 |
| `IDA3CONTAINERREFERENCE` / `IDA3ORGANIZATIONREFERENCE` | 所属容器 / 所属组织 |
| `IDA2TYPEDEFINITIONREFERENCE` | → `WTTypeDefinition.IDA2A2` |
| `DESCRIPTION` | 描述 |
| `BRANCHIDITERATIONINFO` | 版本标识（VR） ※ |
| `IDA3B2FOLDERINGINFO` / `NAMEB2FOLDERINGINFO` | 存储文件夹 / 文件夹名称（ECA 无） |

### 工作流 / 工作项（p11）

| 表 | 列 | 含义 |
|----|----|------|
| `WFProcess` | `IDA2A2` | 唯一标识 |
| | `BUSINESSOBJREFERENCE` | 业务流程对象（VR 串） |
| | `NAME` | 工作流名称 |
| | `IDA3A5` | 流程模板 |
| | `STATE` | 流程状态 |
| | `IDA3C7` | → `WfSharedUserWorkQueue`（用户任务队列） |
| | `IDA3D7` | → `WfSharedPropagationQueue`（流转 / 传播队列） |
| | `IDA3CONTAINERREFERENCE` / `IDA3ORGANIZATIONREFERENCE` | 所属容器 / 所属组织 |
| `WorkItem` | `IDA2A2` | 唯一标识 |
| | `CLASSNAMEKEYB4` | 业务流程对象（VR 串） |
| | `IDA3A4` | → `WTChangeActivity2.IDA2A2`（流程活动） |
| | `STATUS` | 任务状态 |

> 落点写法见决策层 [workflow-basics.md](workflow-basics.md)。

## 二、Link 关系表

### 部件相关（p16 / p21）

| 表 | `IDA3A5` | `IDA3B5` | 含义 |
|----|----------|----------|------|
| `WTPartReferenceLink` | `WTPart` | `WTDocumentMaster` | 部件 → 文档**参考** |
| `WTPartDescribeLink` | `WTPart` | `WTDocument` | 部件 → 文档**说明**（两端皆 Iteration） |
| `WTPartUsageLink` | `WTPart`（父） | `WTPartMaster`（子） | BOM 使用关系 |
| `WTPartSubstituteLink` | `WTPartUsageLink` | `WTPartMaster` | 局部替代（挂在某条 BOM 边上） |
| `WTPartAlternateLink` | `WTPartMaster` | 替代件 `WTPartMaster` | 全局替代（部件对部件） |

`WTPartUsageLink` 的业务属性列（课件称"常用字段"，实为该 Link 的软/硬属性列）：

| 列 | 含义 |
|----|------|
| `VALUEB7` | 位号（componentId / QuantityB7 等另算，字段族带数字后缀） |
| `AMOUNTA7` | 数量 |
| `UNITA7` | 单位 |
| `LINEORDERNUMBER` | 行号 ※（课件写作 `LineNumberIsNull`，疑为截断/错记） |

### 文档相关（p19）

| 表 | `IDA3A5` | `IDA3B5` | 含义 |
|----|----------|----------|------|
| `WTDocumentUsageLink` | `WTDocument`（父） | `WTDocument`（子） | 文档结构 |
| `WTDocumentDependencyLink` | `WTDocument` | `WTDocument` | 文档 ↔ 文档 参考 |

### EPM 相关（p24）

| 表 | 两端列 | 含义 |
|----|--------|------|
| `EPMReferenceLink` | `IDA3A5` / `IDA3B5` → `EPMDocument` / `EPMDocumentMaster` | 2D ↔ 3D 参照 |
| `EPMMemberLink` | `IDA3A5` / `IDA3B5` → `EPMDocument` / `EPMDocumentMaster` | EPM 装配结构；另 `AMOUNTC7` 数量、`UNITC7` 单位 |
| `EPMVariantLink` | `IDA3A5` / `IDA3B5` | EPM 族树结构 |
| `EPMBuildRule` | **`BRANCHIDA3A5` / `BRANCHIDA3B5`** | 部件 ↔ EPM 文档（提供内容 / 所有者 / 图像 / 提供图像）；`BUILDTYPE` = 关系类型 |
| `EPMBuildHistory` | `IDA3A5` / `IDA3B5` + `BUILDTYPE` | 族树 / 装配结构与部件的关系历史 |

> `EPMBuildRule` 的两端列对应两端对象的 `BRANCHIDITERATIONINFO`（课件明确），**不是** `IDA3A5` / `IDA3B5` 的 OID。落点写法见决策层 [oid-query.md](oid-query.md)。

## 三、类型与属性表（p26 / p27）

### 类型（软类型）

| 表 | 列 | 含义 |
|----|----|------|
| `WTTypeDefinitionMaster` | `IDA2A2` | 唯一标识 |
| | `DESCRIPTIONKEY` / `DISPLAYNAMEKEY` / `HIERARCHYDISPLAYNAMEKEY` | 类型描述 / 显示名 / 分级显示名 |
| | `INTHID` | 类型层级（软类型继承） |
| `WTTypeDefinition` | `IDA2A2` | 唯一标识 |
| | `LOGICALIDENTIFIER` | 逻辑标识符 |
| | `NAME` | 名称 |
| | `IDA3MASTERREFERENCE` | → `WTTypeDefinitionMaster.IDA2A2` |

业务对象上的 `IDA2TYPEDEFINITIONREFERENCE` 就指向 `WTTypeDefinition.IDA2A2`；查"这个部件是什么软类型"取这一列。

### 字符串属性（唯一被展开的类型）

| 表 | 列 | 含义 |
|----|----|------|
| `StringDefinition` | `IDA2A2` | 唯一标识 |
| | `NAME` | 属性内部名（逻辑键） |
| | `DESCRIPTION` / `DISPLAYNAME` / `HIERARCHYDISPLAYNAME` | 描述 / 显示名 / 分级显示名 |
| | `IDA3DEFINITIONPARENTREFERENCE` ※ | 关联属性组织器（课件写作 `Ida3DefinitionParentReferenc`，截断） |
| `StringValue` | `IDA2A2` | 唯一标识 |
| | `VALUE` | 属性值（**字符串 IBA 常读 `VALUE2`**，见 [attributes-iba.md](attributes-iba.md)） |
| | `IDA3A6` | → `StringDefinition.IDA2A2` |
| | `IDA3A4` | → 持有者对象（`WTPart` / `WTDocument` …）的 `IDA2A2` |

### 其它属性类型（p27）

课件对这 12 张表**没有展开字段**，"常用字段"一列统一写「参考字符串字段」（= 同上）。

```text
整数         IntegerDefinition  / IntegerValue
布尔         BooleanDefinition  / BooleanValue
URL          UrlDefinition      / UrlValue
实数         FloatDefinition    / FloatValue
参考         ReferenceDefinition/ ReferenceValue
日期和时间   TimestampDefinition/TimestampValue
带单位的实数 UnitDefinition     / UnitValue
```

列结构与 `StringDefinition` / `StringValue` 一致（`NAME` / `VALUE` / `IDA3A6` / `IDA3A4`），以 [attributes-iba.md](attributes-iba.md) 为准。

## 课件存疑项（勿直接照抄）

课件有 3 处描述与平台元数据不符，写 SQL 前先在现网核对：

| # | 课件原文 | 问题 |
|---|---------|------|
| 1 | `VersionIda2VersionInfo` = "大版本(A,B,C)"；`IterationIda2IterationInfo` = "小版本(1,2,3)"（p3 / p5 / p7） | 这两列是**指向 `VersionInfo` / `IterationInfo` 子对象的 OID**，不是可读版本号。可读的大/小版本是 `VERSIONIDA2VERSIONINFO` / `UPDATECOUNTA2`。当成版本号读会拿到一串 ID |
| 2 | `BranchIdIterationInfo` = "唯一标示(VR)"（p3 / p5 / p8 / p9 / p10） | `BRANCHIDITERATIONINFO` 存的是 branch+iteration 组合串，**不是**唯一标识。唯一标识是 `IDA2A2`（OR）。课件同页对 Master 与迭代表混用此描述 |
| 3 | `WTChangeRequest2Master.Ida2a2` = "唯一标示(**OR**)"（p8） | Master 表不会有 OR；课件在部件/文档页把同列写成"唯一标示"，此处应为笔误 |

另：`LineNumberIsNull`、`Ida3DefinitionParentReferenc` 等列名在课件表格里被截断或错记，本文件已按平台惯例补全为 `LINEORDERNUMBER` / `IDA3DEFINITIONPARENTREFERENCE`，**仍以现网元数据为准**。

## 相关

- 库表列通则、版本语义、查不到时的落点：[oid-query.md](oid-query.md)
- 软属性读写与按 IBA 查库：[attributes-iba.md](attributes-iba.md)
- Link 角色与导航 API：[object-relations.md](object-relations.md)
- 流程库表落点：[workflow-basics.md](workflow-basics.md)
- 另一份长表字典（个人笔记 + LWC 元数据）：[`_datatable-notes.md`](_datatable-notes.md)