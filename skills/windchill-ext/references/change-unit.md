# 变更单元

Windchill 二开通常不是只改一个 Java 文件。按目标凑齐组合后再部署。

| 目标 | 典型组合 | 生效 |
|------|----------|------|
| Filter | Java + xconf 注册 + Action `includeFilter` | ant xconf；通常重启 |
| Action | actions XML + actionModels + RB + Processor / JSP / Controller | 拷贝 codebase；通常重启 |
| DataUtility | Java + xconf selector + 列 / 属性绑定 | ant xconf |
| MVC 表 / 树 | `@ComponentBuilder` + mvc 配置（scan 或显式 bean） | 重启 |
| FormProcessor | Processor + actions `command class/method` + 可选 Wizard JSP | 编译部署 |
| SoftType / IBA / OIR / LC | LoadFile（types / rule / lifecycle） | 服务器导入；仓库有 ≠ 现网有 |
| Workflow 机器人 | 流程 XML 表达式 + Java 静态方法 | 编译 + 现网模板导入/同步 |
| 自建 Persistable | `@GenAsPersistable` 模型 + src_gen + modelRegistry + DDL | 建模流程；勿当普通 javac |
| Listener | Java + xconf `wt.services.service.*` | ant xconf + 重启 |
| REST（JAX-RS） | 资源类 + xconf 写入 rest.properties | ant xconf + 重启 |
| Spring MVC | `@Controller` + mvc 配置注册 | 重启 |
| OOTB 同包覆盖 | `src/com/ptc/**` 同名类 | 编译部署；升级高风险 |

## SoftType 与 Persistable

| | SoftType / IBA | `@GenAsPersistable` |
|--|----------------|---------------------|
| 定义 | Type Manager / LoadFile | 模型注解 + JavaGen |
| 存储 | 类型系统 + IBA | 独立表 / POM |
| 常见错误 | 当 Java 模型改 | 只改 SoftType 期望出表 |
