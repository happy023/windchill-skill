# Windchill Java API 编码约束

写 `ext.*` / Helper / 工具类时遵守。与异常、javadoc、命名等通用约束一并生效；本页只收 **Windchill API 常识**。

## 字符串判空

Windchill 通常已内置 `org.apache.commons.lang.StringUtils` 或 `org.apache.commons.lang3.StringUtils`。

- **必须**用 `isBlank` / `isNotBlank` / `isEmpty` / `isNotEmpty` 等
- **禁止**手写 `== null || "".equals(...)` / `trim().length() == 0`

## 标识 / 状态 getter 非 null

- `getNumber()` / `getName()` / `getLifeCycleState()` 等平台标识、生命周期状态 getter **不会返回 null**
- **禁止** `getXxx() == null ? "" : getXxx().toString()` 这类三元兜底，也禁止对结果做 `== null` / 空串防护
- 直接用：`existing.getLifeCycleState().toString()`、`part.getNumber()`

## Link 关联端

- 只要 Link 是从库 / Helper 导航查到的，通常**不必**再判关联端对象是否为 null
- 不要对 `getUses()` / `getUsedBy()` / RoleA / RoleB 再叠一层防御式 null 校验（除非业务明确要处理脏数据）

## 视图 ConfigSpec 查子件（会回退父视图）

`WTPartHelper.service.getUsesWTPartMasters(..., ConfigSpec)`（及同类带 ConfigSpec 的取子 API）：

- 系统按**视图父子关系**解析子件 Iteration
- 例：制造视图是设计视图的子视图 → 传入制造视图 ConfigSpec 时，子件若无制造视图，仍会得到**设计视图**
- 与标准结构浏览器一致：没有制造视图就展示设计视图
- **禁止**据此假定“返回的一定是同视图”，或再手写一层“同视图找不到 = 无子件”的回退逻辑

详见 [object-relations.md](object-relations.md)（WTPartHelper）、[versioning-wip.md](versioning-wip.md)（ConfigSpec / 视图）。

## 集合优先泛型

- 集合类型**若支持泛型，优先用泛型版本**（`List<WTPart>`、`Map<String, WTPart>` 等）
- **禁止**无理由使用裸类型（`List` / `ArrayList` / `HashMap` raw type）
- 平台老 API 本身无泛型（部分 `QueryResult` / 旧集合用法）除外，不要强行包装

## 遍历优先 foreach

- **优先** `for (T item : collection)` 增强 for
- **禁止**在无下标需求时写 `for (int i = 0; i < size; i++)`
- 例外：需要下标、倒序删除、或只能按下标取（如部分 `WTList.getPersistable(i)`）

## 不要擅自兜底

需求写什么就做什么。没有书面要求「找不到再试别的 / 失败当成功 / 缺配置就跳过」时，**禁止**自行加兜底。

| 禁止 | 说明 |
|------|------|
| 名称/常量模糊匹配或别名回退 | 组名、库名、文件夹、流程名、IBA 枚举值按字面量 |
| 缺配置静默放行 | 组/库/路径找不到 → **报错**，让现场立刻暴露 |
| 异常吞掉当成功 | 空 catch、只打日志继续业务成功路径 |
| 多路径「总能查到」 | 先 A 再 B 再 C，掩盖配置错误 |

- 常量与现场配置**一字不差**；代码只查找已有配置，不要程序补建组/文件夹（除非规格写明）。
- 失败一律显式报错给用户；「只 warn 然后继续」≈ 未校验。
- **允许**：菜单 Filter / 可见性对「非成员」返回 false（隐藏入口）。创建/提交/落库默认硬校验。

## 字符串包含用 contains

| 禁止 | 正例 |
|------|------|
| `s.indexOf(part) >= 0` / `> -1` / `!= -1` | `s.contains(part)` |

- 语义是「包含」时写 `contains`；只有真正需要下标位置时才用 `indexOf`。
- 前端 JS：优先 `includes(...)`（环境支持时）；新代码不要再写 `indexOf` 判包含。

## 查询避免重复与循环内逐条查

涉及 PersistenceHelper / navigate / 按对象取关联时：

| 禁止 | 正例 |
|------|------|
| 同一对象同一关联查多次 | 每个节点同类链接**查一次**，结果内存过滤 |
| `for` 每个子件再 `QuerySpec` / 单条 get | 先批量 navigate / 批量 OID，再 Map 组装 |
| 循环内反复触发远程类型判断或重复打开 Persistence | 复用已取出对象；类型判断落在已有结果上 |

**不算重复**：DescribeLink 与 ReferenceLink 是两类关联，各查一次合理。真正的重复是**同一链接对同一节点查了多次**。
