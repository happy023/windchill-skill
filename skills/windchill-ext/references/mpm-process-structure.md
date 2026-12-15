# 工艺路线结构（业务建议）

**定位**：跨项目常见的 MPM 工艺树约定，供分析/方案时建立默认心智模型。  
**落地**：层级软类型名、是否启用并行工序/工序卡、批量 API 是否可用，**一律以当前项目类型定义与代码为准**。

平台 Link / Master·Iteration 通则见 [object-relations.md](object-relations.md)；类型表见 [common-objects.md](common-objects.md)。

## 查询原则（重要）

- 单项目内工艺树**层级固定**（常见 3～5 层），从某层查另一层时：**不要递归漫游**。
- 按已知层差做 **1 次 / 2 次 / 3 次** 定点导航即可（例如工序 → 工步一次 Usage；工艺路线 → 工步则两次或三次，视中间是否有工序卡/并行层）。
- 取子结构优先用**批量** API（`StructHelper.navigateUses` / `navigateUsesToIteration`、`MPMProcessPlanHelper` 等）；具体签名与能力**随 Windchill 版本**变化，以当前版本 API 为准。

## 常见层级（逻辑名 → 平台对象）

逻辑上最多约 5 层；客户常做成 3 层或 5 层，中间层可缺省。

| 逻辑层 | 是否常见 | Windchill 对象 | 说明 |
|--------|----------|----------------|------|
| 工艺路线 | 每家都有 | `MPMProcessPlan` | **顶层**，一棵树一个计划对象 |
| 并行工序 | **项目级**有或无 | `MPMSequence`（多用 OOTB） | 有则在计划下管分支/返回；无则工序全直挂计划 |
| 工序 | 每家都有 | `MPMOperation`（多为操作**软类型/子类**） | 挂在计划下；有并行模式时也可挂在 Sequence 下（可并存） |
| 工序卡 / 作业标准 / 工艺方案 / 作业指导书 | **项目级**有或无 | `MPMOperation`（操作子类） | 有则夹在工序与工步之间；与「工序直挂工步」互斥 |
| 工步 | 基本都有 | `MPMOperation`（操作子类） | 最底层；父只能是工序或中间层之一（由项目模式定） |

要点：业务名称很多，**平台原始类型主要就 3 个**——`MPMProcessPlan`、`MPMSequence`、`MPMOperation`。工序 / 工序卡 / 工步等差异靠 **SoftType（操作子类）** 区分，查结构时先认准 SoftType，再认层级。

### 并行工序：项目级有/无两种模式

与工序卡类似，**是否使用 `MPMSequence` 是项目级约定**，不是单棵树上临时想挂就挂：

| 项目模式 | 计划下的子 | 说明 |
|----------|------------|------|
| **无**并行工序 | 只有 `MPMOperation`（工序） | 全部工序直挂 `MPMProcessPlan` |
| **有**并行工序 | 可有 `MPMSequence`，也可有直挂的工序 | 见下；项目启用了并行能力才会出现 Sequence |

有并行模式时，**同一工艺路线下**两种挂法可以同时存在：部分工序挂在某个 `MPMSequence` 下，部分工序直接挂在 `MPMProcessPlan` 下。

```text
# 模式：无并行（项目未启用 Sequence）
MPMProcessPlan
 └─ MPMOperation（工序）…

# 模式：有并行（项目启用 Sequence；与「无并行」二选一，项目级）
MPMProcessPlan
 ├─ MPMSequence（并行工序；可有多条）
 │     └─ MPMOperation（如 1 工序）
 └─ MPMOperation（如 5 工序，直挂计划）
```

查「计划下所有工序」时：

- 无并行模式：只查 **计划→工序** 一次即可。  
- 有并行模式：要覆盖 **计划→工序** 与 **计划→并行→工序** 两条路径（仍按固定次数定点查，不要递归）。

### 工序之下：中间层与工步二选一（项目级固定）

对**某一个项目**，工步的父级类型是固定的，下面两种模式**不能混用**：

| 项目模式 | 结构 | 工步的父 |
|----------|------|----------|
| **无**工序卡/作业标准等中间层 | 工序 → 工步 | 只能是**工序** |
| **有**工序卡/作业标准/工艺方案/作业指导书等 | 工序 → 中间层 → 工步 | 只能是**中间层**（不能直挂工序） |

```text
# 模式 A：无中间层
MPMOperation（工序）
 └─ MPMOperation（工步）

# 模式 B：有中间层（二选一，与 A 互斥）
MPMOperation（工序）
 └─ MPMOperation（工序卡 / 作业标准 / …）
       └─ MPMOperation（工步）
```

因此：跨层查工步时，深度与 SoftType 过滤按**项目既定模式**写死；不要写成「工序下既可能是工序卡又可能是工步」的模糊递归。

## 父子关系（仅两种 Usage Link）

| 父（Iteration） | 子（Master） | Link |
|-----------------|--------------|------|
| `MPMProcessPlan` | `MPMSequence`（Master） | `MPMSequenceUsageLink` |
| `MPMProcessPlan` | `MPMOperation`（Master） | `MPMOperationUsageLink` |
| `MPMSequence` | `MPMOperation`（Master） | `MPMOperationUsageLink` |
| `MPMOperation` | `MPMOperation`（Master） | `MPMOperationUsageLink` |

即：

- 计划 ↔ 并行：**唯一**用 `MPMSequenceUsageLink`
- 其余父子（计划→工序、并行→工序、工序→工序卡/工步等）：都是 **`MPMOperationUsageLink`**

端类型惯例与其它 Usage 相同：**父 = Iteration，子 = Master**；读业务对象时再解析子 Iteration（`navigateUsesToIteration` 或 `allVersionsOf` + ConfigSpec）。

部件挂工艺计划用 `MPMPartToProcessPlanLink`，属 **双 Iteration** 例外（不是 Usage）；检入后须刷最新，见 [object-relations.md](object-relations.md)。

## 分配 link（工序 → 部件 / 资源）

工序到部件、工作中心、耗用资源走的是**分配 link**，不是 Usage，也不是 Structure 树的一部分：

| Link | roleA（Iter） | roleB（Master） | 用途 |
|------|---------------|-----------------|------|
| `MPMOperationToPartLink` | 工序 | `WTPartMaster` | 分配部件 |
| `MPMOperationToOperatedPartLink` | 工序 | `WTPartMaster` | 加工件 / 非耗用部件 |
| `MPMOperationToWorkCenterLink` | 工序 | `MPMWorkCenterMaster` | 工作中心 |
| `MPMOperationToConsumableLink` | 工序 | **三种具体资源 Master**：`MPMToolingMaster` / `MPMSkillMaster` / `MPMProcessMaterialMaster` | 耗用资源 |

- **耗用资源在存储层没有统一抽象 Master**：`ToConsumable` 的 roleB 类名键落三种具体资源 Master，不是抽象的 `MPMConsumableResourceMaster`（后者只在模型/属性配置文件里作抽象名出现，如 `operationModel.properties`）。读 `ToConsumable` 时按具体类判刀具量具 / 技能 / 辅料，不要假定单一资源类型。
- **分配 link 的父类**：已核 `MPMOperationToPartLink` 走 `MPMOperationRefLinkQuantity`（MPM 带数量中间基类，**不是直接** `ObjectToObjectLink`）；其余三类推断同族（未逐类核）。写通用代码时不要捕 `ObjectToObjectLink` 的强假设去区分分配关系。

## 检出联动（首选项）

现场可配置：检出**工序（操作）**时是否连带检出**工艺计划**。排障「一检出工序计划也被检出」时先查相关首选项，勿默认当成代码强制行为。

## 操作列表排序与行定位

- 处理 `MPMOperation` 列表时，标号常在**操作使用/关系**上（如 0010、0020、0030）；列表宜按该标号排序。
  - 数据库侧列名：`MPMOPERATIONUSAGELINK.OPERATIONLABEL`（WC10.2 实测样本 0010/0020/0022）。该表另有 `EXPRESSION`、`UNIQUEIDENTIFIER` 列，语义未确认，勿臆测用途。
- 改/删/定位业务行：伪唯一键（如毫秒时间戳）会撞车；优先完整 **OID** + 平台按 OID 取对象。排序可用数字主键；伪唯一键仅作模型必填字段时勿当定位键。

## 资源结构（浅层，非任意深）

资源侧与工艺树一样，常见是**约定浅层**，不是任意深度森林：

```text
MPMPlant（分厂）
  └── MPMResourceGroup（资源组）
        └── 具体资源（MPMTooling / MPMProcessMaterial / MPMSkill 等）
```

- 按已知层数逐层 `StructHelper.navigateUsesToIteration`（或批量 navigate → `Map父→子列表`），**不要**任意深度 BFS/递归。
- 个别现场多/少一层组，仍属固定层数：确认后写死次数，不要上通用图搜索。
- **存储层**：资源树与部件 BOM **共用 `WTPARTUSAGELINK`**（Iter → Master，roleA/roleB 用具体资源类名键：`MPMPlant` / `MPMResourceGroup` / `MPMTooling` / `MPMSkill` / `MPMProcessMaterial` / `MPMWorkCenter`）。按 SQL 查资源结构时不要只按「父是 WTPart」过滤，要用两端类名键区分部件行与资源行。
- **层级不是硬保证**：WC10.2 实测除常见 `Plant → Group → 资源` 外，还存在**跨层直挂**（Plant → Skill）和**组嵌套**（Group → Group），以及技能层级（Skill → Skill 向下挂 Skill）。所以「固定 3 层」只能当默认心智模型，先按当前库实际的 roleA/roleB 类名组合确认合法父子关系，再写死导航层数。
- 技能/人员类资源应挂 **`MPMSkill`**，勿挂 `MPMTooling`（否则 `TypeHelper.newInstance` 等易类型参考为空）。工作中心是否用 OOTB `MPMWorkCenter` 或以 SoftType 挂 `MPMTooling`，**以项目类型定义为准**。
- IBA：先按层剪枝再读；批量读优先现有稳定封装，勿为省几次 IBA 另起 StringValue SQL（除非仓内无封装且规格允许）。

### Ext 树节点 id（同资源多父）

同一资源可挂多个资源组。若节点 `id`=编号/oid，ExtJS `TreeStore` 按 id **去重**，树上只剩一份，展开表现为「跳父」。资源树**不要**用业务键当地址 id（让 Ext 自动生成）；业务定位继续用 `oid`。也不要用 `oid` 当 `idProperty`——多挂载仍撞。

## Agent / 方案时怎么用

1. 先确认**当前客户/代码仓**两个独立开关：① 有无 **并行（Sequence）**；② 工序下是 **直挂工步** 还是 **中间层→工步**。  
2. 跨层查询按固定深度写死导航次数，避免通用递归树遍历（除非产品功能本身就是任意深编辑器）。  
3. 仅当启用「有并行」时，汇总工序才合并「直挂计划」与「挂在 Sequence 下」；无并行模式不要查 Sequence。  
4. 批量取子后按 SoftType 过滤；工步只认该仓规定的那一种父类型。  
5. 扫资源按 Plant→组→资源固定层数；勿 BFS；Ext 树勿用业务键作节点 id。  
6. 实现类名、Helper、是否封装批量调用以**当前仓**为准，本文不绑定 `ext.*`。
