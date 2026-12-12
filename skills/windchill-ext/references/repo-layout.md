# 定制仓常见顶层目录

多数 Windchill 二开仓库（非全部）大致如下。具体包名与是否缺某目录以**当前代码仓**为准。

| 目录 | 含义 |
|------|------|
| `src/` | 定制 Java 源码 |
| `src_gen/` | JavaGen / 建模生成的 `_Xxx` 基类；勿手改 |
| `codebase/` | 运行时镜像：actions、mvc、xconf、JSP/JS、已编译 class、注册表 |
| `loadFiles/` | SoftType / Lifecycle / Workflow / OIR / ACL 等加载文件 |
| `db/` 或 `db/sql3/` | 自定义表 DDL、序列等 |
| `wtCustom/` | OOTB 资源 / 模型属性覆盖（rbInfo、properties） |
| `build.xml` | Ant：拷贝、编译、xconf、资源、打包 |

常见子路径：

- Actions：`codebase/config/actions/`（`custom-actions.xml` + 扩展）
- MVC：`codebase/config/mvc/`
- xconf：常在 `codebase/ext/<供应商>/.../*.xconf`
- 定制 JSP：`codebase/netmarkets/jsp/ext/`

`src/**/model` 上的 `@GenAsPersistable` 通常**不走普通 javac**，需建模流程；与 SoftType LoadFile 不是同一条线。

## 建模注解分层

注解包 `com.ptc.windchill.annotations.metadata`。**这套注解就是官方对象的标准建模机制**——12.x Javadoc 里 `WTPart` 自己就挂着 `@GenAsPersistable(superClass = RevisionControlled.class, …)`，读 OOTB 类的 Javadoc 能直接看到注解原文。自建持久化对象与官方对象走的是**同一套机制**，不是旁门左道。

自建持久化对象从一级注解起步，二级/三级挂在一级上。

| 层级 | 内容 |
|---|---|
| **一级**（起点） | `GenAsPersistable`（建表）、`GenAsObjectMappable`（列内存储）、`GenAsBinaryLink`、`GenAsEnumeratedType`、`GenAsPrimitiveType`、`GenAsDatastoreSequence` / `Struct` / `Array` / `Table`、`GenAsUnPersistable` |
| **二级**（一级的属性） | `GeneratedProperty`、`GeneratedForeignKey`、`GeneratedRole`、`DerivedProperty`、`TableProperties`、`IconProperties` |
| **三级**（二级的属性） | `PropertyAccessors`、`PropertyConstraints`、`ColumnProperties`、`ForeignKeyRole`、`MyRole` |

```java
@GenAsPersistable(superClass = WTObject.class,
                  interfaces = { WTContained.class },
                  properties = {
                    @GeneratedProperty(name = "name", type = String.class,
                                       constraints = @PropertyConstraints(required = true))
                  })
public class MyObject extends _MyObject { /* 生成的基类，勿手改 */ }
```

建类后按 `ant -f bin/tools.xml class` / `sql_script` / `bundle` 生成代码与脚本（加长列另有 `custom_column`，见 [attribute-column-extend.md](attribute-column-extend.md)）。

**两条硬约束**：

1. 生成代码（`src_gen` 下）**不可修改**，旧的 preserve 标记机制已废弃。
2. 类必须放在 `$WT_HOME/src` 下，注解生成流程按包路径定位。

查 OOTB 建模样例：`$WT_HOME/codebase/wt/clients/library/api` 的 javadoc 里带建模图与注解示例（不一定每个包都有）。

调环境问题见 [debug-urls.md](debug-urls.md)；builder / 组件注册见 [ui-components.md](ui-components.md)。
