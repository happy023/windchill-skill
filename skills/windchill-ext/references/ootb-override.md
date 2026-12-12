# OOTB 覆盖边界

## 识别

| 位置 | 含义 |
|------|------|
| `src/ext/**`、`codebase/**/ext/**` | 常规定制；仍须验证注册与调用 |
| `src/com/ptc/**` 与 OOTB **同包同名** | 源码级覆盖：类加载时顶替 OOTB，无独立 xconf 注册 |
| `wtCustom/**` | 资源 / 模型属性覆盖（rbInfo、properties 等） |
| `db/**` 下 PTC / mpml 路径脚本 | 可能改 OOTB 表或索引 |

包名 `ext` 是强提示，不是充分条件；`com.ptc` 出现在 src 中必须先确认是否覆盖。

## 风险

- 影响所有走该 OOTB 逻辑的页面与流程
- Windchill 补丁 / 升级易冲突
- 难用「新增扩展点」方式回退

## 修改要求

1. 修改前向用户说明覆盖性质与影响面。
2. 优先评估 ActionModel 覆盖、Filter、Listener、委派等非覆盖手段。
3. 必须覆盖时保持最小 diff，并列入升级检查清单。
