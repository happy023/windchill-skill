# 对象结构关系（Link）

依据知识分享《Windchill批量查询对象关系》、`StructHelper` API，以及 MPM Link 工厂签名归纳。

## Master 与 Iteration

版本化对象成对出现：

| 侧 | 典型类 | 含义 |
|----|--------|------|
| **Master** | `WTPartMaster`、`MPMOperationMaster`、`WTDocumentMaster`、`MPMWorkCenterMaster`… | 身份对象：编号、名称、默认单位等跨版本稳定 |
| **Iteration**（版本对象） | `WTPart`、`MPMOperation`、`WTDocument`、`MPMWorkCenter`… | 可检入/检出、有修订版（如 A.1 / B.2）的具体内容 |

关系要点：

- 多个 Iteration 共享同一个 Master；`iteration.getMaster()` 取回 Master。
- 业务属性、内容、生命周期状态在 **Iteration** 上；按编号查对象常落到 **Master**，再取最新/指定 Iteration。
- 结构 Link 几乎总是：**RoleA = 父侧 Iteration**，**RoleB = 子侧 Master**（Describe、`MPMPartToProcessPlanLink` 等例外，见下）。

```text
Master  ←── 1:N ──→  Iteration (A.1, A.2, B.1, …)
   │                      │
   │                      └── 检出工作副本也是 Iteration
   └── 编号 / 名称等身份属性
```

## 关系角色（RoleA / RoleB）

所有对象关系继承自 `ObjectToObjectLink`，两端即 **RoleAObject** 与 **RoleBObject**。

| 角色 / 角色名 | 含义（常见） |
|---------------|--------------|
| **RoleAObject** | 主对象：一般是上级、**Iteration** |
| **RoleBObject** | 一般是下级、**Master** |
| `Uses` / `UsedBy` | 使用关系：Uses=被用（RoleB），UsedBy=使用者（RoleA） |
| `References` / `ReferencedBy` | 参考关系：References=被参考（RoleB），ReferencedBy=参考方（RoleA） |
| `DescribedBy` / `Describes` | 说明关系（命名以具体 Link 的 `@GeneratedRole` 为准） |

掌握类型后，用对应导航 API：`navigateUses` / `navigateReferences` / `navigateDescribedBys` 等。

### Iteration→Master vs Iteration→Iteration

| 模式 | 典型 Link | RoleA | RoleB |
|------|-----------|-------|-------|
| **Iter → Master**（最常见） | Usage / Reference / Consumable / WorkCenter / Part 分配… | 父 Iteration（或 Holder） | 子 **Master** |
| **Iter → Iter**（例外） | Describe（如 `MPMDocumentDescribeLink`） | 被说明的 Iteration | 说明文档 **Iteration**（钉死某一版） |
| **Iter → Iter**（例外） | `MPMPartToProcessPlanLink` | `WTPart` | `MPMProcessPlan`（两端皆 Iteration；须刷最新） |

为何多数钉 Master：父修订后子身份不变；读时再按配置规范解析成 Iteration。  
Describe 钉 Iteration：说明内容与**某一版**文档绑定。  
部件↔工艺计划钉双 Iteration：link 随两端版本走，旧 iteration 上的 link 不会自动跟到最新版。

部件–文档口语对照（与上表一致）：

- **参考**：部件侧钉文档 **Master**（跨修订仍同一文档身份）  
- **说明**：两边按说明 Link 钉 **Iteration**；大版升级后若未维护说明关系，可能仍指向旧文档 iteration

## 支持版本的两类 Link

口语「这个 link 支持版本」常混两类；**「Iterated」≠ link 自身可版本化**：

| 类型 | 特征 | 典型 |
|------|------|------|
| **A. 迭代作用域 Usage** | 继承 `wt.vc.struct.IteratedUsageLink`；roleA 钉**父 Iteration**，roleB 常钉子 Master；**link 行无独立版本历史**（WC10.2 存储层：无 BRANCH/LATEST/VERSION/CHECKOUT 列、无 `*LINKMASTER`） | `WTPartUsageLink`、`WTDocumentUsageLink`、`EPMMemberLink`、`MPMOperationUsageLink`、`MPMSequenceUsageLink`、`WPSuccessorLink` 等 |
| **B. 普通二元 Link** | `ObjectToObjectLink`（或其子类，非 IteratedUsageLink）；roleA/roleB 仍是 Iteration 或 Master；link 行不升版 | `MPMPartToProcessPlanLink`、`MPMOperationToPartLink` / `ToOperatedPartLink` / `ToWorkCenterLink` / `ToConsumableLink`、Describe 等 |

- **A**：改 link 属性 / 改结构前，**检出或刷到正确的父 Iteration**，再找挂在该父上的 link 行（不是检出 link 本身）。删子前可用 `expand(master, USED_BY_ROLE, IteratedUsageLink.class)` 收 Usage。
- **B**：link 行不升版；双 Iteration 的要刷两端；roleB 钉 Master 的创建/查询传 `.getMaster()`。
- 自建结构用量要「随父迭代」用 `IteratedUsageLink`；若要 **link 行自己有版本列**，另核模型（平台偶有非 IteratedUsage 的带版本 link，如 `HangingChangeLink`），勿默认 IteratedUsage = 可检出。
- WC11+ 是否另有 link 级版本化：未在活体核对前，**勿写成已验证**。

平台常用 IteratedUsageLink（不全举）：

| Link | RoleA（常见） | RoleB（常见） |
|------|---------------|---------------|
| `WTPartUsageLink` | `WTPart` | `WTPartMaster` |
| `WTDocumentUsageLink` | 文档 Iteration | 文档 Master |
| `EPMMemberLink` | EPM 结构侧 Iteration | 成员 Master |
| `MPMOperationUsageLink` | `MPMOperationHolder` | `MPMOperationMaster` |
| `MPMSequenceUsageLink` | `MPMSequenceHolder` | `MPMSequenceMaster` |
| `WPSuccessorLink` | `AbstractWorkPackage` | `AbstractWorkPackageMaster` |

## 常见 Link 一览

工艺主链（部件 → 工艺计划 → 操作 → 部件/资源）上最常用的是前 7 个 MPM link；其余见文档 / 配置类。

| Link | 说明 |
|------|------|
| `MPMPartToProcessPlanLink` | 部件 ↔ 工艺计划/路线（**双 Iteration**） |
| `MPMOperationUsageLink` | 操作挂接（计划/序列/操作 → 子操作；`IteratedUsageLink`） |
| `MPMSequenceUsageLink` | 序列挂接（计划 → 并行序列；`IteratedUsageLink`） |
| `MPMOperationToPartLink` | 操作 → 分配部件（组件分配） |
| `MPMOperationToOperatedPartLink` | 操作 → 加工件 / 非耗用部件 |
| `MPMOperationToWorkCenterLink` | 操作 → 工作中心 |
| `MPMOperationToConsumableLink` | 操作 → 耗用资源（辅料/刀具/量具等） |
| `WTPartUsageLink` | 部件使用关系（BOM 上下级） |
| `ConfigurableDescribeLink` | 可配置说明关系 |
| `ConfigurableReferenceLink` | 可配置参考关系 |
| `MPMDocumentReferenceLink` | MPM 对象 → 参考文档（Master） |
| `MPMDocumentDescribeLink` | MPM 对象 → 说明文档（Iteration） |

平台另有 SCC / 质量 / 公式 / 工厂定位等 MPM link（类名可搜），二开主链极少直接操作；遇未知类型先按 `@GenAsBinaryLink` 看 role，再定是否刷最新。

### MPM / 文档端类型（有工厂证据）

| Link | Role A | Role B | 端类型 |
|------|--------|--------|--------|
| `MPMPartToProcessPlanLink` | `WTPart` | `MPMProcessPlan` | **Iter → Iter** |
| `MPMOperationUsageLink` | `MPMOperationHolder` | `MPMOperationMaster` | Iter → Master（`IteratedUsageLink`，迭代作用域） |
| `MPMSequenceUsageLink` | `MPMSequenceHolder` | `MPMSequenceMaster` | Iter → Master（`IteratedUsageLink`，迭代作用域） |
| `MPMOperationToPartLink` | `MPMOperationHolder` | `WTPartMaster` | Iter → Master |
| `MPMOperationToOperatedPartLink` | `MPMOperationHolder` | `WTPartMaster` | Iter → Master |
| `MPMOperationToWorkCenterLink` | `MPMOperation` | `MPMWorkCenterMaster` | Iter → Master |
| `MPMOperationToConsumableLink` | `MPMOperation` | 三种具体资源 Master：`MPMToolingMaster` / `MPMSkillMaster` / `MPMProcessMaterialMaster` | Iter → Master（无统一抽象 Master 类） |
| `MPMDocumentReferenceLink` | `MPMDocumentManageable` | `WTDocumentMaster` | Iter → Master |
| `MPMDocumentDescribeLink` | `MPMDocumentManageable`（describes） | `WTDocument`（describedBy） | Iter → Iter |
| `WTPartUsageLink` | 父 `WTPart` | `WTPartMaster` | Iter → Master（`IteratedUsageLink`） |

规律：roleB 多数钉 Master（子对象升版不使 link 失效）；roleA 钉 Holder / 操作 Iteration；`MPMPartToProcessPlanLink` 与 Describe 为双 Iteration 例外。创建 Master 端时**必须显式传 `.getMaster()`**。

```text
WTPart（Iteration）
  --MPMPartToProcessPlanLink--> MPMProcessPlan（Iteration）  ※ 两端都要刷最新

MPMOperationHolder（Iteration）
  --MPMOperationUsageLink (uses)--> MPMOperationMaster
       └── 再解析为子工序 Iteration（见 navigateUsesToIteration）

工序 Iteration
  --…ToPartLink / …ToOperatedPartLink / …ToWorkCenterLink / …ToConsumableLink--> *Master
  --MPMDocumentReferenceLink--> WTDocumentMaster  → 常取最新 WTDocument
  --MPMDocumentDescribeLink--> WTDocument（Iteration）
```

## 创建 / 查询 / 删除（速查）

查询 / 创建传 **Master**（roleB 侧）是 Usage 与多数分配 link 的通用惯例。

| 操作 | API | 要点 |
|------|-----|------|
| **创建** | `XxxLink.newXxxLink(A, B)` → `PersistenceHelper.manager.save(link)` | roleB 为 Master 时传 `obj.getMaster()`；双 Iteration 传两侧最新 Iteration |
| **导航**（一侧→全部 link） | `PersistenceHelper.manager.navigate(obj, ROLE常量, Link.class, false)` | `onlyOtherSide=false` 得 Link；`true` 得另一端 |
| **精确配对** | `manager.find(Link.class, parent, USED_BY_ROLE, childMaster)` | Usage 常用 `USED_BY_ROLE`；**child 传 Master**，勿传子 Iteration |
| **按 Master 反查全部 Usage** | `manager.expand(master, IteratedUsageLink.USED_BY_ROLE, IteratedUsageLink.class, false)` | 删对象前收集使用关系；也可用具体子类如 `WTPartUsageLink.class` |
| **批量正向 / 反向** | `StructHelper.service.navigateUses` / `navigateUsedBy` / `navigateReferences` | `navigateUsedBy` 起点常为 **Master**；见下节 |
| **MPM 树专用** | `MPMProcessPlanHelper.getMPMOperationUsageLinks` / `getSequenceUsageLinks` | 工艺树场景可直接用 |
| **删除** | `PersistenceHelper.manager.delete(link)` | 先确认 `getRoleAObject()` 属于当前父；删业务对象前宜先 expand 收齐 Usage |

## StructHelper（批量导航）

类：`wt.vc.struct.StructHelper`  
用途：批量查询相关对象，或对象之间的 Link。

### `navigateUses` 签名要点

```text
WTKeyedMap navigateUses(WTCollection iterations, Class iteratedUsageLinkClass, boolean onlyOtherSide)
```

| 参数 | 含义 |
|------|------|
| `iterations` | 查询起点集合（通常是 Iteration） |
| `iteratedUsageLinkClass` | 可选；传入则结果里是 **Link**（如 `MPMOperationUsageLink.class`）；不传则另一端对象 |
| `onlyOtherSide` | `false` → 取 UsageLink；`true` → 取 **RoleB 的 Master** |

同类还有：`navigateUsedBy`、`navigateUsedByCount`，以及带 **ConfigSpec** 的：

- `navigateUsesToIteration(...)` — Usage 端是 Master 时，按配置规范展开为 **Iteration**
- `navigateUsedBy(master 或 collection, IteratedUsageLink.class / 具体 Usage 类, …)` — 从 **Master** 反查谁在用；删前排查 / where-used 常用

参考 / 说明：

| 场景 | API |
|------|-----|
| 参考文档 | `navigateReferences` / `navigateReferencedBy` |
| 说明文档 | `navigateDescribedBys` |

### 结果处理

返回 `WTKeyedMap`：key 为传入对象的 `ObjectReference`，value 为 `WTList`（Link 或另一端，视参数而定）。

```java
for (Object entryObj : keyedMap.entrySet()) {
    WTKeyedMap.WTEntry entry = (WTKeyedMap.WTEntry) entryObj;
    WTObject object = (WTObject) ((ObjectReference) entry.getKey()).getObject();
    WTList children = (WTList) entry.getValue();
    for (int i = 0; i < children.size(); i++) {
        WTObject child = (WTObject) children.getPersistable(i);
    }
}
```

### 读文档时的差异

| 关系 | 取文档方式（常见） |
|------|-------------------|
| Reference | Link → `getReferences()` 得 Master → 再解析最新/指定 Iteration |
| Describe | Link → `getDescribedBy()` 直接为 `WTDocument` Iteration |

## WTPartHelper（BOM）

类：`wt.part.WTPartHelper`

| 方法 | 用途 |
|------|------|
| `getUsesWTPartMasters(..., ConfigSpec)` | 按视图 ConfigSpec 取子件 Master（及 UsageLink） |
| `getUsesWTParts(WTList parents, ConfigSpec configSpec)` | 批量取子件 Iteration；结果 `Persistable[][][]` 下标与入参 `WTList` 顺序一致；`p[0]`= `WTPartUsageLink`，`p[1]`= 子 `WTPart`（已是 Iteration） |
| `getUsesWTParts(parent, configSpec)`（单父） | 每条为 `Persistable[2]`：`[0]`= Link，`[1]`= 子侧 |

**单父结果下标是平台契约，勿互换：**

| 下标 | 含义 |
|------|------|
| `[0]` | `WTPartUsageLink`（父→子这条 Link） |
| `[1]` | 子件一侧；配了 `LatestConfigSpec` 时正常为**最新小版 Iteration** |

`getUsedByWTParts(master)` 是另一套 where-used 形态，**不要**和 `getUses` 的二元组共用「对调 Link」写法。

**特例：`[1]` 可能是 Master。** 数据异常（迭代不可用）或当前用户**无权限看迭代**时，平台可能只给出 Master（如 `WTPartMaster`）。业务只认 Iteration 时：

- **跳过**该行（`continue`）或按需求显式抛错。
- **不要**用 `instanceof` 判断 Link 在 `[0]` 还是 `[1]` 再对调。
- **不要**再 `filteredIterationsOf(Master)` 硬解析成最新版当正常数据（掩盖权限/数据问题）。

```java
QueryResult qr = WTPartHelper.service.getUsesWTParts(parent, new LatestConfigSpec());
while (qr.hasMoreElements()) {
    Persistable[] pair = (Persistable[]) qr.nextElement();
    WTPartUsageLink link = (WTPartUsageLink) pair[0];
    if (!(pair[1] instanceof WTPart)) {
        continue; // 异常/无权限时可能是 Master
    }
    WTPart child = (WTPart) pair[1];
}
```

**视图回退（易误判）：** 传入视图 ConfigSpec 时，系统按视图**父子关系**解析子 Iteration。制造视图是设计视图的子视图时，用制造视图查子件，若子件没有制造视图，仍会落到设计视图——与标准 PSB 一致。不要假定“返回的一定是同视图”，也不要再手写一层同视图回退。编码禁令见 [java-coding-constraints.md](java-coding-constraints.md)。

## MPM 专用 Helper（相对 StructHelper）

`com.ptc.windchill.mpml.processplan.MPMProcessPlanHelper`：

| 方法 | 用途 |
|------|------|
| `getMPMOperationUsageLinks(MPMOperationHolder)` | 取工序下操作 Usage Link |
| `getSequenceUsageLinks(MPMSequenceHolder)` | 取计划下顺序 Usage Link |

与 `StructHelper.navigateUses(..., MPMOperationUsageLink.class, …)` 同类能力；MPM 树场景常直接用前者。

## Master → Iteration（ConfigSpec）

从 Master 落到要用的 Iteration：

1. `VersionControlHelper.service.allVersionsOf(master)`（或 `allIterationsOf`）
2. 用 `ConfigSpec` 过滤：如 `LatestConfigSpec`、`WTPartStandardConfigSpec`（视图）
3. `configSpec.process(qr)` 后取结果

`StructHelper.navigateUsesToIteration(..., ConfigSpec...)` 则是 Usage 导航时一步做到 Master→Iteration。

## Link 与检出

Usage / Reference 类 Link 的 RoleA 是 **Iteration**：检出改**结构挂接**时，检出的是 **RoleA（父）**，不是 link 行。

- 检出后旧 Link 仍指向旧 RoleA Iteration，需按新 RoleA + RoleB（及 BOM 的 `componentId` / 组件分配的 `componentIdPath`）重新查找 Link。
- 同一父下同一子 Master 可挂多条 Usage（不同 componentId），仅按 A/B 定位不够。
- **`IteratedUsageLink`**：改数量/位号等前先拿到**正确父迭代上的 link 行**（检出父或刷最新父后再 navigate/find），勿在旧父迭代的 link 上改。

## 注意事项（MPM / 结构 Link）

1. **双 Iteration 必须刷最新**：`MPMPartToProcessPlanLink` 两端都是 Iteration。部件或工艺计划检入后，旧 link 仍指向旧版本。读业务时：`navigate` → 过滤 `isLatestIteration()`（或等价）→ 必要时对 Master 再取最新 Iteration。Describe 类同理。
2. **IteratedUsageLink 改前找对父迭代**：BOM / 工艺 Usage 挂在父 Iteration 上；拿到的若是旧父上的行，改属性或删关系会打在旧结构上。
3. **roleB 钉 Master 的不用为子对象刷 link**：`MPMOperationToPartLink` / `ToWorkCenterLink` / `ToConsumableLink` 等，子升版不使 link 失效；但**创建 / find 时必须传 `.getMaster()`**，勿把 Iteration 当 roleB。
4. **勿用旧 Iteration 的持久化 ID 查 link**：按 `IDA3A5` / `IDA3B5` 等列等值查询时，ID 绑在具体 Iteration 上；用旧版 ID 查不到新结构上的 link。应先拿到最新 Iteration（或 Master 侧角色）再 `navigate` / `find`。
5. **删对象前 expand 收齐 Usage**：`expand(master, USED_BY_ROLE, IteratedUsageLink.class)`（或具体 Usage 类）收集 where-used，再删，避免遗留脏 link。
6. **删除单条 link 前校验层级**：确认 `getRoleAObject()`（或项目约定的父角色）属于当前操作父对象，避免跨层误删。

## 标识（编号/名称）

编号、名称在 **Master** 的 `IdentificationObject` 上；改标识用 `IdentityHelper.service.changeIdentity(master, identity)`。对象须未检出，且对所有版本有修改权限（否则 `VersionControlException`）。

## 相关

- 工艺业务层级与定点/批量查询建议：[mpm-process-structure.md](mpm-process-structure.md)
- 对象类型：[common-objects.md](common-objects.md)
- 检出 / ConfigSpec / 标识：[versioning-wip.md](versioning-wip.md)
- OID / QuerySpec：[oid-query.md](oid-query.md)
- 标准 API 细例：以本 skill 各平台参考为准
