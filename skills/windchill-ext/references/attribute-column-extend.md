# 扩展已建模属性列长度（方案指引）

**用途**：当用户要加长 **名称 / 编号** 等**已建模（MBA）**属性时，按本文给出**可执行方案提纲**（查哪类、改哪份 properties、跑哪些命令、再对库）。  
**非用途**：不授予 Agent 在现场直接改库 / 跑 `custom_column` 的能力；Agent **只出方案与核对清单**，由实施人员在维护窗口执行。

依据 PTC CS 类文章归纳（如 CS434265 文档 Name/Number、CS229123 MPM 资源 Name；父类型常再指向 CS214280 / CS155068）。具体上限值、SQL 以**本机 `infoReport` / `upgrademanager -cs` 报告**为准，勿照抄示例数字。

## 先分清扩的是什么

| 诉求 | 路径 | 本文？ |
|------|------|--------|
| 加长 **Name / Number** 等建模属性（Master 表列） | `wtCustom` + `custom_column` + 库表 DDL | **是** |
| SoftType **IBA**：类型管理器上的长度约束 | 类型与属性管理 | 否 → [attributes-iba.md](attributes-iba.md) |
| SoftType **IBA**：`StringValue` 存储列不够长 | `wtCustom/wt/iba/value/valueModel.properties` + `custom_column`（`wt.iba.value`）+ 改 `VALUE`/`VALUE2` | 否 → [attributes-iba.md](attributes-iba.md)「加长字符串 IBA 存储列」 |
| 新增业务字段 | SoftType IBA 或 `@GenAsPersistable` | 否 → 扩展点表 |

名称、编号在 **Master** 上（见 [versioning-wip.md](versioning-wip.md)）。扩的是 Master 类属性上限，并连带 DB 列。

**自建模型的对应约束**（拉 `custom_column` 前先知道，见 [persistence-modeling.md](persistence-modeling.md)）：

| 约束 | 表现 |
|------|------|
| 列宽 = 字符上限 × `wt.db.maxBytesPerChar` | `upperLimit=100` + 因子 3 → `VARCHAR2(300)` |
| **列宽封顶 4000 字节**（仅 `String` 属性） | `upperLimit=4000` 生成的是 `VARCHAR2(4000)`，不是 12000；集合/数组属性走 BLOB 不受此限。要更长只能拆列 |
| 标识符按 **30 字节封顶并截断** | `classnamekeycontainerReference` → 实际列名 `classnamekeycontainerReferen`；**列名以生成的 DDL 为准** |

即：**新建对象**的长字段上限受 4000 字节硬顶，`custom_column` 只能改 OOTB 已建模类，**改不了这个封顶**。

## 方案输出应包含的块

Agent 回答「怎么扩」时，按序给出（缺一项则方案不完整）：

1. **对象与属性**：业务对象 → 实际建模类（多为 `*Master`）→ 属性名（`name` / `number` …）  
2. **继承**：若子类型继承父类型同名属性，**先扩父、再扩子**（例：MPM 资源 Name 继承 WTPart Name → 先按 WTPart 相关 CS，再写 MPM 的 `*Model.properties`）  
3. **前提**：服务器已装 **信息建模器（Info*Engine / 建模相关组件以现场为准）**；`windchill version` 可核对  
4. **现状取证**：对目标 Master 跑 `infoReport`，记录 `UPPER_LIMIT`  
5. **配置落点**：`wtCustom/.../<area>Model.properties` 中 `类名.属性.UpperLimit=<字符上限>`  
6. **生成**：`ant -f bin/tools.xml custom_column -Dgen.input=<包路径>`  
7. **复核**：再跑 `infoReport`，确认上限已变  
8. **库表**：`upgrademanager -cs` → 读 `Upgrade/UpgradeReports/CompareSchema` → **按报告**执行 DDL（含索引 drop/recreate）；字符上限与 DB `VARCHAR` 字节/字符换算因库而异，**禁止臆造 SQL**。换算因子取 `codebase/wt.properties` 的 **`wt.db.maxBytesPerChar`**（默认 1；为 3 时脚本目录是 `db/sql3`，否则 `db/sql`）——**步骤 2 的文档在第 8 步之前就要确认这个值**，它同时是 `CompareSchema` 校验的对象，错了 `-cs` 报告不可信（见 [config-properties.md](config-properties.md)）  
9. **生效**：重启 Windchill；再测保存超长值  
10. **风险与回退**：备份、维护窗口、多节点、升级后是否覆盖 `wtCustom`、相关索引与复合唯一约束  

## 标准流程（逻辑顺序）

```text
确认属性类型（建模 Name/Number，非 IBA）
  → 查继承：是否先扩父类型（WTPart / WTDocument / …）
  → infoReport <Master类>          # 看当前 UpperLimit
  → 编辑 wtCustom/**/**Model.properties
        XxxMaster.name.UpperLimit=N
        XxxMaster.number.UpperLimit=M   # 若扩编号
  → ant -f bin/tools.xml custom_column -Dgen.input=<包>
  → infoReport 复核
  → upgrademanager -cs → 按 CompareSchema 报告改库
  → 重启 → 功能验证
```

### 配置与 gen.input 对照（示例，非穷尽）

| 场景 | properties 位置（均在 `wtCustom/` 下） | `-Dgen.input` 示例 |
|------|----------------------------------------|-------------------|
| WTDocument 名称/编号 | `wt/doc/docModel.properties` → `WTDocumentMaster.name|number.UpperLimit` | `wt.doc` |
| WTPart 名称（及继承方的前置步骤） | 以 CS214280 / CS155068 为准 | 以该 CS 为准 |
| MPM 工作中心/工厂/资源组等 | `com/ptc/windchill/mpml/mpmlModel.properties` → 如 `MPMCompatibleMaster.name.UpperLimit` | `com.ptc.windchill.mpml` |
| MPM 技能/工装/工艺物料等耗用资源 | `.../mpml/processplan/operation/operationModel.properties` → 如 `MPMConsumableResourceMaster.name.UpperLimit` | `com.ptc.windchill.mpml.processplan.operation` |

同一业务「名称」可能落在不同 Master / 不同 properties 文件；方案里必须写清**类名 + 文件 + gen.input**，并引用对应 CS。

### 取证与改库命令（名称级，参数由方案填空）

```text
infoReport <完整Master类名>
# 报告常见于 <Windchill>/temp/ ；搜属性名与 UPPER_LIMIT

ant -f bin/tools.xml custom_column -Dgen.input=<包>

upgrademanager -cs
# 报告目录：<Windchill>/Upgrade/UpgradeReports/CompareSchema
# 仅执行报告中的 DDL；示例中的 VARCHAR2 长度不可直接套用
```

## Agent 行为约束

- **只产出方案**：步骤、文件路径模板、需查的 CS 号、核对项、风险；**不**在用户未明确要求维护操作时调用现场改库 / 改 `wtCustom` / 重启。  
- **不编造 DDL**：列长、索引名以 CompareSchema 为准；注意多字节下「字符上限」与 DB 列宽不一致。  
- **不把 IBA / SoftType 长度问题套成本流程**。  
- **继承未处理则方案无效**：子类型报错但只改子 properties、未扩父上限时明确指出缺口。  
- 版本以用户环境与现行 CS 为准；文中版本区间仅作来源参考。

## 自建 Persistable：组合索引

`@GenAsPersistable` 的 `tableProperties` 可用 `compositeIndex1`（及同类属性）声明组合索引，例如：

```java
tableProperties = @TableProperties(
    compositeIndex1 = "+ colA + colB + colC",
    tableName = "MyTable",
    oracleTableSize = com.ptc.windchill.annotations.metadata.OracleTableSize.LARGE
)
```

列名与拉模产物一致；改索引后需按建模流程重拉并执行 DDL。

## 与其它文档

- Master 上的标识属性：[versioning-wip.md](versioning-wip.md)  
- IBA / SoftType：[attributes-iba.md](attributes-iba.md)  
- 部署生效通则：[deploy-activation.md](deploy-activation.md)
