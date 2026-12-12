# 常见平台对象（内部名）

对象与 Master 成对出现时，业务逻辑常在版本对象（Iteration）上，编号/名称查询常落到 Master。客户软类型内部名以当前仓常量类 / 类型管理器为准。

## Master 与 Iteration

| | Master | Iteration（版本对象） |
|---|--------|----------------------|
| 作用 | 身份：编号、名称、默认单位等跨修订稳定 | 内容与状态：可检入检出、有修订版（A.1 / B.2…） |
| 典型 API | `getNumber()` / `getName()` / `getLifeCycleState()`（平台保证非 null，勿为空校验或 `== null ? ""` 兜底） | `getMaster()`、生命周期、内容文件 |
| 关系 | 一个 Master 对应多个 Iteration | 检出工作副本也是 Iteration |

结构 Link 惯例：**RoleA ≈ 父 Iteration，RoleB ≈ 子 Master**（Describe 等例外为 Iter→Iter）。  
导航与 Link 表见 [object-relations.md](object-relations.md)。  
检出 / ConfigSpec / 标识见 [versioning-wip.md](versioning-wip.md)。

## 常见能力接口

| 接口 | 含义 |
|------|------|
| `Mastered` / `Versioned` / `RevisionControlled` | Master / 版本对象 / 修订控制 |
| `Workable` | 可检入检出 |
| `IBAHolder` | 可挂软属性 |
| `LifeCycleManaged` | 生命周期状态 |
| `ViewManageable` | 视图 |
| `WTContained` / `IteratedFoldered` | 容器 / 文件夹 |
| `ContentHolder` | 主内容 / 附件 |
| `ObjectToObjectLink` | 二元关系基类 |

## PDM / 文档

| 业务名 | 类型 / 类 |
|--------|-----------|
| 部件 | `wt.part.WTPart` |
| 部件 Master | `wt.part.WTPartMaster` |
| 使用关系（BOM） | `wt.part.WTPartUsageLink` |
| 文档 | `wt.doc.WTDocument` |
| 文档 Master | `wt.doc.WTDocumentMaster` |
| CAD 文档 | `wt.epm.EPMDocument` |
| CAD 文档 Master | `wt.epm.EPMDocumentMaster` |

## 变更 / 成熟度

| 业务名 | 类型 / 类 |
|--------|-----------|
| 更改通告（ECN 等） | `wt.change2.WTChangeOrder2` |
| 更改通告 Master | `wt.change2.WTChangeOrder2Master` |
| 更改请求 | `wt.change2.WTChangeRequest2` |
| 更改请求 Master | `wt.change2.WTChangeRequest2Master` |
| 更改任务（ECA 等） | `wt.change2.WTChangeActivity2` |
| 更改任务 Master | `wt.change2.WTChangeActivity2Master` |
| 升级请求 / 签审包 | `wt.maturity.PromotionNotice` |
| 受管基线 | `wt.vc.baseline.ManagedBaseline` |

挂接粒度（易混）：

- **签审包 / 基线**：常钉到对象的**小版本（Iteration）**；按部件找签审包时往往要扫各 iteration。
- **更改单（ECN 等）**：常按 **VR / 大版本** 语义关联，与签审包不同。
- **ECA 改后对象**：加入的必须是**最新 iteration**；否则可能加不进去且**不报错**。

## MPM 工艺计划

| 业务名 | 类型 / 类 |
|--------|-----------|
| 工艺计划 | `com.ptc.windchill.mpml.processplan.MPMProcessPlan` |
| 工艺计划 Master | `com.ptc.windchill.mpml.processplan.MPMProcessPlanMaster` |
| 工序 / 操作 | `com.ptc.windchill.mpml.processplan.operation.MPMOperation` |
| 工序 Master | `com.ptc.windchill.mpml.processplan.operation.MPMOperationMaster` |
| 标准工序 | `com.ptc.windchill.mpml.processplan.operation.MPMStandardOperation` |
| 标准工序 Master | `com.ptc.windchill.mpml.processplan.operation.MPMStandardOperationMaster` |
| 工序序列 | `com.ptc.windchill.mpml.processplan.sequence.MPMSequence` |
| 工序序列 Master | `com.ptc.windchill.mpml.processplan.sequence.MPMSequenceMaster` |

## MPM 资源

资源类多继承 `MPMResource` 体系（部分场景也可按部件视图处理）。

| 业务名 | 类型 / 类 |
|--------|-----------|
| 工艺资源（基类） | `com.ptc.windchill.mpml.resource.MPMResource` |
| 工艺资源 Master | `com.ptc.windchill.mpml.resource.MPMResourceMaster` |
| 工厂 | `com.ptc.windchill.mpml.resource.MPMPlant` |
| 工作中心 | `com.ptc.windchill.mpml.resource.MPMWorkCenter` |
| 工作中心 Master | `com.ptc.windchill.mpml.resource.MPMWorkCenterMaster` |
| 工装 / 工具 | `com.ptc.windchill.mpml.resource.MPMTooling` |
| 工装 Master | `com.ptc.windchill.mpml.resource.MPMToolingMaster` |
| 技能 | `com.ptc.windchill.mpml.resource.MPMSkill` |
| 技能 Master | `com.ptc.windchill.mpml.resource.MPMSkillMaster` |
| 工艺物料 | `com.ptc.windchill.mpml.resource.MPMProcessMaterial` |
| 工艺物料 Master | `com.ptc.windchill.mpml.resource.MPMProcessMaterialMaster` |
| 资源组 | `com.ptc.windchill.mpml.resource.MPMResourceGroup` |

工艺结构 Link（工序树、工作中心、被操作件、耗用、文档）见 [object-relations.md](object-relations.md)。  
工艺路线业务层级（计划/并行/工序/工序卡/工步）与定点查询建议见 [mpm-process-structure.md](mpm-process-structure.md)。

## 容器 / 文件夹 / 主体

| 业务名 | 类型 / 类 |
|--------|-----------|
| 容器 | `wt.inf.container.WTContainer` |
| 文件夹 | `wt.folder.SubFolder` |
| 柜 / 根文件夹 | `wt.folder.Cabinet` |
| 用户 | `wt.org.WTUser` |
| 组织 | `wt.org.WTOrganization` |
