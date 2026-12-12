# 版本 / 检出 / ConfigSpec

平台 API 速查（`wt.vc.*` / `wt.enterprise.*`）。不含任何 `ext.*` 封装。

Master / Iteration 概念见 [common-objects.md](common-objects.md)；结构 Link 与检出后重查见 [object-relations.md](object-relations.md)。

## 核心类型

| 类型 / 服务 | 用途 |
|-------------|------|
| `Mastered` / `Versioned` / `RevisionControlled` | Master、版本对象、修订控制 |
| `Workable` / `WorkInProgressHelper` | 检入检出 |
| `CheckoutLink` | 检出结果，取工作副本 |
| `VersionControlHelper` | 版本/迭代列表 |
| `LatestConfigSpec` / `ViewConfigSpec` / `WTPartStandardConfigSpec` | 从多版本结果中筛要用的 Iteration |
| `IdentityHelper` + Master 上 `IdentificationObject` | 改编号/名称 |

## 检出 / 检入 / 撤销

```text
已是工作副本 → 直接用
已检出但拿到的是原件 → workingCopyOf(workable)
未检出 → checkout(workable, checkoutFolder, note) → 工作副本
```

- 检入 / 撤销：先确保操作的是**工作副本**，再 `checkin` / `undoCheckout`。
- 检出文件夹：`WorkInProgressHelper.service.getCheckoutFolder()`。
- 改结构属性前通常要检出；读可不检出。
- 未检出却对已检入对象 `PersistenceHelper.manager.save` 失败：常见是 **WIP 监听**否决（非 `save` 内建检出判断）。排障见 [persistence-events.md](persistence-events.md)。

## 版本列表 → 最新 / 指定视图

```text
allVersionsOf(master|versioned) 或 allIterationsOf(...)
  → ConfigSpec.process(qr)
  → 得到目标 Iteration
```

| ConfigSpec | 典型用途 |
|------------|----------|
| `LatestConfigSpec` | 最新迭代 |
| `ViewConfigSpec` / `WTPartStandardConfigSpec` | 按视图（Design / Manufacturing 等） |

`ViewHelper.service.getView(name)` / `getParent(view)` / `getAllViews()` 用于解析与回溯父视图。

**视图父子回退：** 带视图 ConfigSpec 取 BOM 子件（如 `WTPartHelper.service.getUsesWTPartMasters`）时，会沿视图父链回退。例：制造视图 ← 设计视图；传入制造视图而子件无制造迭代时，仍解析出设计视图——与标准结构浏览器一致。见 [object-relations.md](object-relations.md)、[java-coding-constraints.md](java-coding-constraints.md)。

## 标识变更

编号、名称在 **Master** 的 `IdentificationObject` 上：

1. `master.getIdentificationObject()` → `setNumber` / `setName`
2. `IdentityHelper.service.changeIdentity(master, identity)`
3. 必要时 `PersistenceHelper.manager.refresh(iteration)`

约束：对象未检出，且对所有版本有修改权限；否则 `VersionControlException`。

## 删除选项（UI 语义）

部件等「删除」对话框常见三项（表述随版本略有差异）：

| 选项 | 含义 |
|------|------|
| 所有小版本 | 删掉所选**修订版**下全部 iteration（如删 B.*，保留 A.*） |
| 所有修订版本 | 删掉该对象全部版本（对象从系统消失）；包/项目群对象可能不适用 |
| 最新小版本 | 只删该修订下最新 iteration |

与 API 删除范围设计应对齐，避免「只想删一版却清掉 Master」。

## SQL / 报表：「最新」三层（易漏）

`LatestConfigSpec` 管 API；手写 SQL 要同时处理：

| 层 | 列 / 条件 | 含义 |
|----|-----------|------|
| 小版本 | `LATESTITERATIONINFO = 1` | 每个大版本各留最新小版本，**不是**整条 Master 一行 |
| 大版本 | `VERSIONSORTIDA2VERSIONINFO` 自连接排除更大者 | 跨修订唯一「最大」大版本 |
| 检出 | `STATECHECKOUTINFO`：`c/i` / `c/o` / `wrk` | `wrk` 是工作副本，可与公共区并存；同 VERSIONSORT 打不掉 |

公共区统计常见：`NVL(STATECHECKOUTINFO,'c/i') <> 'wrk'`。是否连 `c/o` 一起排除，取决于要不要在「检出中」仍看见公共区原件。

**QuerySpec 勿把「只要检入件」提前 AND 进最新查询。** 在求「最新」的 `QuerySpec` 里直接加 `STATECHECKOUTINFO = c/i`（或等价常量），可能把**当前最新却处于检出**的那行滤掉，结果落到**更旧的检入小版**。正确顺序：先按最新语义取齐（`LatestConfigSpec` / 三层条件），**取出后再**按检出态过滤或跳过 `wrk`/`c/o`。

**关联对称：** UsageLink / MemberLink 挂的是某一侧迭代。只对一端做「最新三层」、对另一端只做 `LATEST` 或不排除 `wrk`，仍会因多条迭代乘出行。凡结果里每个 Versioned 角色，都按业务决定是否套同一套规则。

仍多行再查：`IDA3VIEW`（多视图各有版本序列）、Link 是否一对多、`ONEOFFVERSION` / `VARIATION`。修订应用**最新已发布**作源，否则易报错。

Java 侧：`LATEST_ITERATION` + `LatestConfigSpec.process`（或 `appendSearchCriteria`）才等价「每 Master 一条」；**只做** `LATEST_ITERATION` 会留下 A/B/C 各一行。

## OID 与版本串

- 标准对象 OID：`ReferenceFactory` 解析 `OR:…`
- 版本显示：`RevisionControlled` 的 version / iteration（如 A.1）
- 版本相关引用串与普通 OID 不同，勿混用
- `allIterationsOf` 在 Product↔Project 共享 / Convert to PDM Check Out 等场景可能多出一次性版本，过滤时要注意

详见 [oid-query.md](oid-query.md)。
