# 信息页（Info Page）扩展

信息页 = **三段 actionModel（定制菜单 / Tab / 内容）+ 一个 Info Builder**。改哪儿由症状决定：改菜单找定制菜单，改 Tab 列表找 TabSet，改整页换 Builder。

信息页校验用 `UIComponentValidator`，**不是** action 菜单用的 `SimpleValidationFilter`（后者见 [action-models.md](action-models.md)）。

## 组成与调用链

Title Bar（Item Identification / Status Glyph / Lifecycle State）→ Tab → Third-level Nav → Content Area。

```text
info page action → 按 @TypeBased 查目标对象的 Info Builder
                 → 查不到则回退：父类 / SoftType 继承链上的 info page
                 → Builder 取数 → infoPage.jsp → infoPage tag 生成 infoModel JSON → 前端渲染
```

**回退规则是高频坑**：改 `WTPart` 的 info page 会连带影响所有未自定义的 SoftType 子类；想让子类有独立页面，必须给它注册自己的 Builder。

## 三段 actionModel

| 段 | Part 示意名 | 作用 |
|---|---|---|
| 定制菜单 | `third_level_nav_part` | 内容清单 |
| Tab 列表 | `partInfoPageTabSet` | Tab 与顺序 |
| Tab 内内容 | 如 `partInfoDetailsTab` | 该 Tab 底下的具体 action |

第三段只在 Tab 用了 `<submodel>` 时才存在。任一层 `<submodel>` 指向的 model 缺失即断链。

### 显示规则（隐蔽，最常见的"配了不显示"）

| Tab 写法 | 内容是否还要登记到定制菜单 |
|---|---|
| `<submodel name="...">` | **必须**登记，否则不显示 |
| `<action name="..." type="..."/>` | 不必登记 |

即：Tab 用 `<submodel>` 时，里面的 action 要在定制菜单 model 里也写一遍；Tab 直接写 `<action>` 则一条就够。

一个 Tab 放多段内容必须用 `<submodel>`；Tab 直接 `<action>` 只能放一段。

Part 定制菜单的 OOTB submodel 取值：`general` / `relatedItems` / `changes` / `history` / `collaboration` / `prodAnalytics`。

## Info Builder

```java
@TypeBased(value = "wt.part.WTPart|com.example.MyPart")     // 竖线分隔，可挂多个类型
@ComponentBuilder(value = ComponentId.INFOPAGE_ID)
public class MyInfoBuilder extends AbstractInfoConfigBuilder
                             implements ComponentDataBuilder {

    public Object buildComponentData(ComponentConfig c, ComponentParams p) {
        return p.getContextObject();
    }

    protected InfoConfig buildInfoConfig(ComponentParams p) throws WTException {
        InfoComponentConfigFactory f = getComponentConfigFactory();   // 注意：不是 ComponentConfigFactory
        InfoConfig cfg = f.newInfoConfig();
        cfg.setNavBarName("my_customize_menu");    // 必填 → 定制菜单 model 名
        cfg.setTabSet("myInfoPageTabSet");         // 必填 → Tab model 名
        return cfg;
    }
}
```

| `InfoConfig` 方法 | 必填 | 说明 |
|---|---|---|
| `setNavBarName()` | ✅ | 定制菜单 actionModel 名 |
| `setTabSet()` | ✅ | Tab actionModel 名 |
| `setActionList()` | | Action 菜单；不设则沿用父对象 |
| `setHelpContext()` | | 形如 `part.view` |
| `setView()` | | 自定义 view JSP，须位于 `codebase/WEB-INF/jsp` |
| `setComponent()` | | 改标题栏 identification line |

标题栏状态图标：`f.getStandardStatusConfigs()` → 逐个 `cfg.addComponent(...)`。

### 怎么知道 OOTB 用了哪些 model 名

去 javadoc / OpenGrok 读该类型的 OOTB Builder，抄它 `setNavBarName` / `setTabSet` 里的字符串。改 info page 之前**先做这一步**，不要猜 model 名。

现场也有工具路径：信息页开 JCA Debug，右侧 Action Model Report 直接给出模型名与其 Definition File。

## Tab / Action 可见性校验

```java
public class MyValidator extends DefaultUIComponentValidator {
    public UIValidationResultSet performFullPreValidation(
            UIValidationKey key, UIValidationCriteria criteria, Locale locale) throws WTException {
        WTPrincipal p = SessionHelper.manager.getPrincipal();
        boolean ok = OrganizationServicesHelper.manager.isMember(
                OrganizationServicesHelper.manager.getGroup("CSC"), p);

        UIValidationResultSet set = UIValidationResultSet.newInstance();
        set.addResult(UIValidationResult.newInstance(key,
                ok ? UIValidationStatus.ENABLED : UIValidationStatus.HIDDEN));
        return set;
    }
}
```

挂载点两种，xconf 写法不同：

| 目标 | XML 侧 | xconf `selector` | xconf `requestor` |
|---|---|---|---|
| `<submodel>`（Tab 显隐） | 该 model 内写 `<includeFilter name="<model 名>"/>` | model 名 | `null` |
| `<action>`（内容显隐） | **不用改 actions.xml** | action 名 | 该 action 的 `<objecttype>` 类 |

```xml
<Service context="default" name="com.ptc.core.ui.validation.UIComponentValidator">
  <Option serviceClass="com.example.v.MyValidator" selector="myTab" requestor="null"/>
</Service>
```

## 自定义 services properties（勿直接改 OOTB service.properties）

想把自己的 validator / dataUtility 挂到独立 properties，不污染 OOTB：

1. 建 `codebase/ext/<供应商>/<name>.properties` 与同名 `.xconf`，xconf 的 `targetFile` 指向上面那个 properties。
2. 把路径追加到 `site.xconf`：

   ```xml
   <Property overridable="true" targetFile="codebase/wt.properties"
             name="wt.services.applicationcontext.WTServiceProviderFromProperties.defaultPropertyFiles"
             value="service.properties,…,<供应商>/<name>.properties"/>
   ```

3. `xconfmanager -p` + 重启 Method Server。

## Layout 与 Screen Type（新 SoftType 属性区空白时先看这里）

| 事实 | 后果 |
|---|---|
| Screen Type 由平台固定，不可自造 | layout 只能挂在既有 Screen Type 上 |
| 一个 Screen Type 只能被**一个** layout 占用（default layout 除外） | 建了占用的那个，建别的 layout 时就选不到它 |
| **layout 名字无意义，Screen Type 才决定生效范围** | 改 layout 名字不改变行为 |
| 新建 SoftType 子类会**丢掉继承来的全部 layout** | 必须给新类型建 `Default Layout`（Screen Type = All），否则属性面板走平台兜底 |
| create / edit / info page 属性集不同 | 要按 Screen Type 拆成多个 layout |

OOTB action ↔ ComponentId（`type` 均为 `object`）：

| action | ComponentId | 用途 |
|---|---|---|
| `visualizationAndAttributes` | `ComponentId.VIS_AND_ATTRIBUTES` | info 页「可视化 + 属性」 |
| `primaryAttributes` | `ComponentId.PRIMARY_ATTRIBUTES` | 主属性 |
| `attributes` | `ComponentId.ATTRIBUTES_ID` | info 页「更多属性」 |

新建 Java 业务对象类型时建议实现 `TypeManaged` 接口，否则用不上 layout 特性。

Screen Type 取值以 Type Manager 界面的列表为准，勿凭记忆枚举常量。

## 临时隐藏属性面板项 / 表格列

同一内部名（如 `thePersistInfo.modifyStamp`）可能同时出现在属性面板与 JCA 表格列，做法不同。

| 出现位置 | 做法 |
|----------|------|
| 详细信息属性面板 | 前端 CSS |
| JCA 表格列 | Ext `colModel.setHidden`，或后端重写该表格 Builder |

属性面板布局按类型、子类型继承；改一类型盖不住全站。

### 属性面板：用 CSS（Ajax 后插入）

属性面板是信息页打开后 Ajax 插入的。外壳/`begin_custom` 先执行时节点可能还不存在 → **CSS** 比等 DOM 稳。值单元格用 `[attrid="内部名"]`；标签 `id` 是内部名再拼数字，用 `[id^="内部名"]`。范围限制在信息页容器（如 `#infoPagemainInfoPagePanel`），只藏目标单元格，不要藏整行。

### JCA 表格列：用 Ext setHidden

JCA 表格是 `table-layout: fixed`。CSS `display:none` 会留下空白列宽。应在表格事件里调 Ext 列模型 `cm.setHidden(列序号, true)`。

- `afterrender` 时 colModel 可能未就绪；用 `datarendered`，表格刷新后再藏一次用 `renderTableEnd`。
- 已知表格 id 时：`Ext.ComponentMgr.onAvailable` + `PTC.jca.table.Utils.getTable` 更准。
- 前端 JS 事件细节见 [frontend-js.md](frontend-js.md)。

### 后端覆盖产品表格

同名 `@ComponentBuilder` 覆盖；`ColumnConfig.setHidden(true)` 对**产品已有列**常被表格视图盖回显示。`getComponents()` 是不可变列表，删列需改父对象内部 List（反射）。多对象共用同一表格组件时，按 `pageOid` 类型分支，非目标直接 `super`。列配置通则见 [ui-components.md](ui-components.md)。

## 排查

| 症状 | 先查 |
|---|---|
| Tab 不显示 | 该 Tab 用 `<submodel>` 还是 `<action>`；submodel 的内容是否已登记进定制菜单 |
| 改了 SoftType 子类没反应 | 子类有没有自己的 `@TypeBased` Builder；没有就会回退父类 |
| Action 菜单是父对象那套 | `setActionList()` 没设 |
| 属性区空白 / 没有属性 | 新 SoftType 是否建了 Default Layout（Screen Type = All） |
| 覆盖没吃到 | [debug-urls.md](debug-urls.md) → Action Model Report 的 `Overridden By` / `Definition File` |
| Tab 有但显示条件不对 | `UIComponentValidator` 的 `selector` 与 `requestor` 是否对上 |
| 属性面板藏了又出现 | 是否改的是某一 SoftType 布局（盖不全站）；或 CSS 选择器未命中 Ajax 后节点 |
| 表格列 CSS 藏了仍占宽 | 改用 Ext `setHidden`；`setHidden` 被盖回 → 查视图或改 Builder |

---
来源：PTC《WC10 Client Customization-2》p8 / p10-18 / p20-24 / p28 / p38-39 / p48-54 / p110。内容随版本变化，Screen Type 取值与 model 属性名以现场为准；带 WC10 痕迹的项已在上文注明。
