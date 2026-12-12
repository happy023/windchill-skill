# `wc type attr-add-api` 开发技术文档

> 目标环境：Windchill **10.2** / JDK **1.7**（禁止用 Java 8+ 语法）  
> 实现位置：`src/java/helper/WcTypeAttr.java`（服务端）+ `commands/type_cmd.py`（CLI）  
> 对照命令：`wc type attr-add`（LoadFileSet XML 路径，见 `_type_attr_xml.py`）

本文记录 API 路径的设计、调用链，以及开发过程中反复踩过的坑。后续改 LWC 属性相关 helper 时请先读「踩坑清单」。

**实现风格：** 主路径对 Windchill LWC/IBA API **直接 import 调用**；仅会话绑定等跨版本差异点保留薄反射。默认走 `TypeDefinitionManager.updateTypeDef`，`TypeDefinitionLoader` 仅作 fallback。

---

## 1. 命令定位

| 命令 | 机制 | 适用场景 |
|------|------|----------|
| `wc type attr-add` | 导出类型 XML → 插入属性 → `LoadFileSet` | 稳定、与官方导入一致；步骤多、慢 |
| `wc type attr-add-api` | MethodServer 内直接调 LWC Java API | 无 XML、适合脚本/agent；依赖正确拼 WriteView |

**产品约定（重要）：**

- 两个命令**彼此独立**，`attr-add-api` **不得**在失败时内部回退到 `attr-add`。
- 调用方自行决定改用哪条路径。
- IBA 软属性默认；`--hard` 走硬属性定义类。
- **多值约束**：类型属性**默认单值**。`--multi-value` 可切换为多值（一个属性可保存多个值）。
- **显示名拆分**：`-d` 是业务中文名（类型属性用这个）。全局可重用 IBA 自动写成 `中文名(逻辑名)` 方便类型管理器搜索；若 `-d` 已带 `(逻辑名)` 后缀，挂到类型上时会剥掉。例：`-d "是否辅料"` 或 `-d "是否辅料(isAuxiliaryMaterial)"` → 全局 `是否辅料(isAuxiliaryMaterial)`，类型属性 `是否辅料`。

```bash
wc type attr-add-api wt.part.WTPart myAttr -t string -d "显示名" --yes --admin-user wcadmin
wc type attr-add-api wt.part.WTPart myTags -t string -d "标签" --multi-value --yes --admin-user wcadmin
```

成功时 JSON 中 `displayName` 为类型属性显示名，`ibaDisplayName` 为全局可重用属性显示名；`method` 为 `TypeDefinitionLoader` 或 `TypeDefinitionManager`（见下文双路径）。

---

## 2. 架构与调用链

```
CLI (type_cmd.py)
  └─ RemoteMethodServer: WcHelper "type-attr-add" ...
       └─ WcTypeAttr.doTypeAttrAdd
            ├─ SessionServerHelper.setAccessEnforced(false)
            ├─ bindEffectivePrincipal(asUser)     # 必须有管理员会话；差异方法薄反射
            ├─ resolveJavaType(dataType)
            └─ addAttributeViaAPI
                 ├─ [IBA] ensureIBADefinition     # DefinitionLoaderWithCache.createAttrDefinizer
                 ├─ Primary: TypeDefinitionManager.updateTypeDef
                 └─ Fallback: TypeDefinitionLoader  # modeled 根类型上常失败
```

### 2.1 与 LoadFileSet 的对应关系

`attr-add` 的两步（见 `_type_attr_xml.py`）在 API 路径中一一映射：

1. **全局 IBA 池**：`DefinitionLoaderWithCache.createAttrDefinizer`（organizer 名 `WCCLI`）
2. **挂到类型**：主路径为 `TypeDefinitionManager.getTypeDefView` → 组装 WriteView → `updateTypeDef`。  
   `TypeDefinitionLoader` 仅作 fallback（WC 10.2 modeled 根类型上常因缓存/布局失败）。

### 2.2 关键类（WC 10.2）

| 类 | 作用 |
|----|------|
| `com.ptc.core.lwc.server.cache.TypeDefinitionManager` | `getTypeDefView` / `updateTypeDef` |
| `com.ptc.core.lwc.common.view.TypeDefinitionWriteView` | 类型可写视图 |
| `com.ptc.core.lwc.common.view.AttributeDefinitionWriteView` | 属性可写视图 |
| `com.ptc.core.lwc.server.cache.DatatypeManager` | `getDatatypeView(String)` |
| `com.ptc.core.lwc.server.cache.PropertyDefinitionManager` | 查 `displayName` 等 PropertyDefinition |
| `com.ptc.core.lwc.common.view.PropertyValueWriteView` | 属性上的属性值（显示名等） |
| `wt.iba.definition.DefinitionLoaderWithCache` | 创建全局 IBA 定义 |

探构造器签名优先用远端：

```bash
javap -classpath %WT_HOME%/codebase -public com.ptc.core.lwc.common.view.TypeDefinitionWriteView
javap -classpath %WT_HOME%/codebase -public com.ptc.core.lwc.common.view.AttributeDefinitionWriteView
javap -classpath %WT_HOME%/codebase -public com.ptc.core.lwc.common.view.PropertyValueWriteView
```

不要猜参数顺序；**以 javap 泛型实参名为准**。

---

## 3. Path B 正确拼装要点（已验证）

### 3.1 `TypeDefinitionWriteView`

WC 10.2 公共构造器中三个 `Collection` 的元素类型固定为：

1. `PropertyValueReadView` → **props**（`getAllProperties()`）
2. `AttributeDefinitionReadView` → **attrs**（`getAllAttributes()`）
3. `LayoutDefinitionReadView` → **layouts**（`getAllLayouts()`）

推荐优先用 **16-arg**（带 `TypeIdentifier` + `ReadViewIdentifier`），以便 `updateTypeDef` 能对准已有类型：

```text
(String name, boolean deleted, WTContainerRef orgRef, ObjectIdentifier parentId,
 Collection props, Collection attrs, Collection layouts,
 boolean sync, TypeIdentifier, ReadViewIdentifier,
 boolean typed, boolean subTypeable, boolean protected, boolean modeled,
 AttributeTemplateFlavor, String namespace)
```

身份字段用 **`getReadViewIdentifier()`**，不要误用 `getOid()`（类型不同，会导致反射 `argument type mismatch`）。

构造成功后：

- `setUpdateCount(readView.getUpdateCount())`（乐观锁）
- `setAddNewAttsToDefGrp(true)`
- `setAttribute(attrWriteView)`
- `TypeDefinitionManager.updateTypeDef(typeWrite)`

### 3.2 `AttributeDefinitionWriteView`（10-arg）

```text
(String attDefClass, String name, DatatypeReadView,
 AttributeDefDefaultView iba, QuantityOfMeasureDefaultView qom,
 DisplayStyleReadView viewStyle, DisplayStyleReadView editStyle,
 Collection<PropertyValueReadView> props, boolean deleted,
 Collection<AttributeDefaultValueReadView> defaultValues)
```

| 参数 | 正确取值 |
|------|----------|
| `attDefClass` | IBA：`com.ptc.core.lwc.server.LWCIBAAttDefinition`；硬：`...LWCHardAttDefinition`（也可从已有属性 `getAttDefClass()` 偷） |
| `name` | 属性逻辑名 |
| `DatatypeReadView` | **不可 null**；`DatatypeManager.getDatatypeView("java.lang.String")` 等 |
| `iba` | IBA 时 `findIBADefView(name)`，须先 `ensureIBADefinition` |
| 第 10 参 | 是 **defaultValues**，不是 constraints |

**多值约束**：10-arg 构造器本身不含 multiValue 参数；创建后调用
`AttributeDefinitionWriteView#setMultiValue(boolean)` 施加单/多值约束。
实现用薄反射（`setMultiValueQuietly`）——方法不存在或调用失败只打日志不阻断，
避免跨版本缺方法时整条 add 失败。CLI 侧 `--multi-value/--single-value` 控制，
**默认单值**；`multiValue` 同时出现在成功 payload 中。

### 3.3 `displayName` 属性值

`PropertyValueWriteView` **没有** `(String)` 构造器。正确做法：

1. `PropertyDefinitionManager.getAllPropertyDefViews()` 找到名为 `displayName` 的定义  
2. `new PropertyValueWriteView(PropertyDefinitionReadView)`  
3. `setValue(...)` / `setValue(Locale, ...)` / `setDefault(true)`

**两套显示名不要写成同一个字符串：**

| 位置 | 显示名 | 例 |
|------|--------|----|
| 全局可重用 IBA（`DefinitionLoaderWithCache`） | `中文名(逻辑名)` | `是否辅料(isAuxiliaryMaterial)` |
| 类型属性（`AttributeDefinitionWriteView`） | 只要中文名 | `是否辅料` |

`-d` 传哪一种都可以：helper / LoadFileSet 会剥掉与逻辑名匹配的 `(xxx)` 后缀再挂类型，全局侧再补上。括号内不是本属性逻辑名时不剥（避免 `温度(℃)` 被误伤）。硬属性没有全局 IBA 池，只写类型侧中文名。

### 3.4 Datatype

`getDatatypeView(javaType)` 在部分环境对别名返回 null。实现里会：

1. 尝试 `java.lang.String` / 简单名 / 其它别名  
2. 从同类型已有属性上「偷」匹配的 `DatatypeReadView`  
3. 失败时 dump `getAllDatatypeViews()` 名称便于诊断  

`wc api invoke` **不能**当字段链去调 `DatatypeManager.getXxx.getYyy`；静态入口用 `wc api call`，helper 内应直接调用 `DatatypeManager`。

---

## 4. 踩坑清单（必读）

### 坑 1：MethodServer 缓存 class，改 helper 不重启等于没改

症状：本地/`codebase` 已是新 class，报错栈行号/文案仍是旧逻辑。

处理：

```bash
wc helper redeploy --yes
wc server restart --yes
# 等 MethodServer 真正起来后再测（status 里可能只显示 servermanager）
```

`api describe` / `attr-add-api` 触发的自动编译只更新磁盘上的 class，**不保证** MS 热加载。

### 坑 2：远端 `javac -encoding GBK`，注释禁止非 ASCII

`→`、`—`、中文注释等会导致：

```text
错误: 编码GBK的不可映射字符
```

Helper 源码注释/字符串字面量保持 ASCII；中文显示名只作为运行时参数传入。

### 坑 3：`PersistenceHelper.manager.save(Object)` 不可用

`PersistenceHelper.manager` 是动态代理，签名是 `Persistable`，不是 `Object`。  
对 LWC 视图对象会报类似 `Cannot find save/store method on com.sun.proxy.$ProxyN`。  
属性持久化必须走 **TypeDefinitionManager / Loader**，不是 PersistenceHelper。

### 坑 4：RMS 进 MethodServer 时常无 Principal

未绑定用户时 IBA/类型管理会权限失败或行为异常。

处理顺序（见 `bindEffectivePrincipal`）：

1. `SessionServerHelper.manager.setAccessEnforced(false)`  
2. `SessionHelper.setAuthenticatedPrincipal(asUser)`（优先）  
3. 回退 `setPrincipal` / `setAdministrator` 等  

CLI 侧必须带 `--admin-user`（及 keyring/`WC_API_PASSWORD`）。

### 坑 5：TypeDefinitionWriteView 三个 Collection 顺序写错

错误顺序不会在 `getConstructor` 阶段失败（擦除后都是 `Collection`），而在 `newInstance` 内部变成：

- `ClassCastException: AttributeDefinitionReadView cannot be cast to PropertyValueReadView`  
- 或被包装成含糊的构造失败  

**固定顺序：props → attrs → layouts。** 不要用「六种排列盲试」当长期方案；javap 已写明泛型。

### 坑 6：反射 `IllegalArgumentException: argument type mismatch`

这是 **实参运行时类型与形参不匹配**（例如把 `ObjectIdentifier` 槽位塞了 `ReadViewIdentifier`），不是 Collection 元素强转失败。

排查：对每个实参打日志 `getClass().getName()`，对照 javap。尤其：

- 类型身份：`getReadViewIdentifier()` ≠ `getOid()`  
- `getParentId()` / `getOrgRef()` 允许 null，但非 null 时类型必须对  

### 坑 7：`AttributeDefinitionWriteView` 两个 String 顺序反了

表象：

```text
WTException: Invalid attribute definition class 'myAttr12'.
```

日志里明明 `attDefClass=com.ptc.core.lwc.server.LWCIBAAttDefinition`，工厂却把 **属性名** 当成定义类。

WC 10.2 上 10-arg 构造器实际是 **`(attDefClass, name, ...)`**，不是直觉上的 `(name, attDefClass)`。  
LoadFileSet XML 里 `<csvname>` / `<csvattDefClass>` 的顺序与 Java 构造器参数顺序**不要混为一谈**。

### 坑 8：`Datatype must not be null`

构造 `AttributeDefinitionWriteView` 时第 3 参 `DatatypeReadView` 必填。  
仅靠 `string` → 未解析成 `java.lang.String` 的 view 时会炸。必须显式解析或从已有属性复制。

### 坑 9：PropertyValueWriteView 不能 `new("displayName")`

可用构造器都依赖 `PropertyDefinitionReadView`（或 copy）。缺定义时用 `PropertyDefinitionManager` 枚举，或从已有属性 `getPropertyValueByName("displayName")` 偷定义。

### 坑 10：Path A `TypeDefinitionLoader` 在 modeled 根类型上脆弱

常见：

- `Cached type attribute list is null!`  
- `Unable to find parent for type`（`endProcessTypeDefinition` → `updateInheritedLayouts`）

因此 Path A 失败后切 Path B 是预期行为，不是「API 整条废了」。  
`beginUpdateTypeDefinition` / 从 loader `returnObjs` 抠 WriteView 再 `updateTypeDef` 曾作为中间方案，最终稳定路径是 **手工拼 WriteView + updateTypeDef**。

### 坑 11：失败后 IBA 定义可能已创建

`ensureIBADefinition` 在挂类型之前执行。若后续 `updateTypeDef` 失败，全局 IBA 池里可能已有同名定义。

- 重试同名：日志会 `IBA already exists`，一般可继续只挂类型  
- 测新逻辑：换新属性名（如 `myAttr13`），避免和半成品状态纠缠  

### 坑 12：属性显示名空白——用了 TYPE 级 PropertyDefinition

`PropertyDefinitionManager.getAllPropertyDefViews()` 里同名 `displayName` 可能先命中
**类型** 持有者（`LWCTypeDefinition`）。挂到属性上会被 Type Manager 忽略，IBA 池显示名正常但类型属性无显示名。

处理：优先从同类型已有属性 `getPropertyValueByName("displayName").getPropDef()` 偷定义；
或按 `getPropHolderClass()` 过滤只保留 ATT/Attribute holder。LoadFileSet 对照：
`isDefault=false`，同时写 `csvvalue` 与 `locale_zh_cn`。
属性已存在时再跑同名 `attr-add-api` 会走更新显示名路径。

### 坑 13：不要把 `attr-add-api` 失败回退成 `attr-add`

产品明确要求两条命令独立。Python 侧失败即 `ok: false` 退出，由用户/agent 改调 `attr-add`。

### 坑 14：探 API 时工具选错

| 需求 | 用 |
|------|----|
| 静态方法 `Foo.getInstance()` | `wc api call Foo.getInstance --yes` |
| 实例方法链 `Helper.service.xxx` | `wc api invoke ...` |
| 列 public 方法 | `wc api describe FQCN` |
| 构造器签名 | 远端 `javap -public`（describe **不含**构造器） |

### 坑 15：注释与代码不一致会再踩坑

曾出现注释写 `(name, attDefClass)`、代码已改为 `(attDefClass, name)`。以实测 + javap + 工厂报错为准，改代码时同步改注释。

---

## 5. 排障流程建议

1. **确认 helper 版本与 MS 已加载新 class**（redeploy + restart）。  
2. `wc logs tail methodserver --grep "type-attr-add"`，看 `WriteView` / `datatype` / `attDefClass` / `PropertyDef` 日志。  
3. 对照本文「踩坑清单」匹配异常文案。  
4. 仍怀疑构造器时：远端 `javap` 相关 WriteView，核对参数顺序与元素类型。  
5. 确认 IBA 是否已半创建：同名重试或换名。  
6. API 路径确认无解时，改用 `wc type attr-add`（LoadFileSet），不要改 CLI 做静默回退。

---

## 6. 验证记录（WC 10.2 / pdm.example.com）

| 步骤 | 结果 |
|------|------|
| IBA `DefinitionLoaderWithCache` | 成功 |
| Path A `TypeDefinitionLoader` 挂到 `wt.part.WTPart` | 常失败（缓存/parent） |
| Path B `updateTypeDef` + 正确 WriteView | **成功** |
| 示例 | `myAttr13` string → `ok: true`, `method: TypeDefinitionManager` |

---

## 7. 相关文件

| 路径 | 说明 |
|------|------|
| `src/java/helper/WcTypeAttr.java` | API 实现（核心） |
| `src/java/helper/WcHelper.java` | 命令分发、`--as` / password-file |
| `src/windchill_cli/commands/type_cmd.py` | `attr-add` / `attr-add-api` CLI |
| `src/windchill_cli/commands/_type_attr_xml.py` | LoadFileSet 模板（对照语义） |
| `docs/loadfileset-import.md` | LoadFileSet 通用说明 |
| `skills/windchill-cli/SKILL.md` | Agent 使用约定（两命令独立） |

---

## 8. 后续若升级 Windchill 版本

不同小版本 LWC 构造器重载可能增减。升级后务必：

1. 重新 `javap` WriteView / PropertyValueWriteView  
2. 用全新属性名跑通 soft + hard  
3. 核对 `attDefClass` 全限定名是否仍为 `LWCIBAAttDefinition` / `LWCHardAttDefinition`  
4. 更新本文「踩坑」与参数表，避免把 10.2 结论硬套到其它版本  
