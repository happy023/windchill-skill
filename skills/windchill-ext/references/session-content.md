# 会话 / 事务 / 生命周期 / 内容 / 视图

平台 API 速查。不含任何 `ext.*` 封装。

## 会话与权限

| API | 用途 |
|-----|------|
| `SessionHelper.getLocale()` / `getPrincipal()` | 当前 locale、用户 |
| `SessionHelper.manager.setAdministrator()` / `setPrincipal` | 提权后务必在 `finally` 恢复 |
| `SessionServerHelper.manager.setAccessEnforced(false/true)` | 临时关闭权限校验，`finally` 恢复 |
| `AccessControlHelper.manager.hasAccess(obj, AccessPermission.…)` | 显式鉴权 |

提权与关 ACL 仅用于明确的系统任务；业务默认路径应走正常权限。

## 事务

`wt.pom.Transaction`：`start` → 业务 → `commit`；异常 `rollback`。嵌套与 `PersistenceException` 行为以现场 POM 为准。长事务勿夹带需独立提交的标识变更等操作（部分标识 API 文档要求不在外层事务中）。

## 生命周期

| API | 用途 |
|-----|------|
| `LifeCycleManaged.getLifeCycleState()` | 当前 `State` |
| `State.getDisplay(locale)` / `getStateKey()` | 显示名 / 内部键（如 `RELEASED`） |
| `LifeCycleHelper.service.getLifeCycleTemplateReference` + `reassign` | 重分配模板（需容器上下文） |

状态过滤、最新已发布等业务规则 = 查询结果再按 `State` + ConfigSpec 筛选，不是单独一种对象类型。

## 视图

- `ViewManageable.getView()`；`ViewHelper.service.getView(name)`
- 无精确匹配时可 `getParent(view)` 上溯
- BOM / 部件 Iteration 选择常与 `WTPartStandardConfigSpec` 联用（见 [versioning-wip.md](versioning-wip.md)）

## 内容（文件）

面向 `ContentHolder`：

| API | 用途 |
|-----|------|
| `ContentHelper.service.getContentsByRole(holder, ContentRoleType.PRIMARY/SECONDARY/…)` | 按角色取 `ApplicationData`（**优先**） |
| `ApplicationData.newApplicationData(holder)` | 新建内容项 |
| `ContentServerHelper.service.updateContent` / 流式写入 | 上传（以版本 API 为准） |
| `ContentHelper.getDownloadURL(holder, appData, …)` | 下载 URL |

PRIMARY / SECONDARY 等角色语义依对象类型与业务约定。

**禁令：** `ContentHelper.service.getContents(null)`（及对 null holder 按 role 取内容）会 **NPE**，前端常冒成 500。取内容前必须判空 holder；生成挂点对象与查看取点对象必须一致。MPM 说明文档常用 `MPMDocumentDescribeLink`（见 [object-relations.md](object-relations.md)）。
