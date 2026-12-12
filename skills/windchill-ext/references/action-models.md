# Action / ActionModel 扩展

不要改 PTC OOTB `config/actions/*.xml`。用自定义扩展文件**同名 model / objecttype**覆盖。

OOTB 原文件在服务器 `Windchill/codebase/config/actions/`（如 `FolderManagement-actionModels.xml`）；定制仓常无完整副本，需要时从现场拷。

## 入口与两套 XML

常见总入口（路径以当前仓为准）：

| 文件 | 作用 |
|------|------|
| `codebase/config/actions/custom-actions.xml` | include 各 `ext/*-actions.xml` |
| `codebase/config/actions/custom-actionModels.xml` | include 各 `ext/*-actionModels.xml` |
| `codebase/config/actions/ext/` | 扩展文件目录 |

| 类型 | 习惯命名 | 职责 |
|------|----------|------|
| 动作定义 `*-actions.xml` | 如 `extPart-actions.xml` | 动作名、URL/Processor、`windowType`、Filter、RB |
| 菜单模型 `*-actionModels.xml` | 如 `extFolderManagement-actionModels.xml` | 某界面有哪些动作、顺序、分隔线 |

只定义动作不挂 model → 菜单不可见。只在 model 写 `<action>` 却未定义 → 点了报错或不出。

```xml
<objecttype name="myType" resourceBundle="com.example.resource.MyRB">
  <action name="myAction">
    <command url="netmarkets/jsp/ext/.../xxx.jsp" windowType="popup"/>
    <includeFilter name="MyFilter"/>
  </action>
</objecttype>
```

model 中引用：`<action name="myAction" type="myType"/>`。

## 扩展文件约定

1. 命名：`ext` + OOTB 原文件名（如 `FolderManagement-actionModels.xml` → `extFolderManagement-actionModels.xml`）。大小写跟仓内现有文件走（现场可能混用 `actionModels` / `actionmodels`）。
2. 目录：常见为 `codebase/config/actions/ext/`。
3. **新文件**必须被加载入口登记，否则不加载。常见两种：
   - `custom-actions.xml` / `custom-actionModels.xml` 里 **include**（多数环境默认）
   - 或 `wt.properties` 的 `com.ptc.netmarkets.util.misc.customActions` / `customActionModels`（逗号分隔路径列表；用 `xconfmanager --add … -t codebase/wt.properties` 再 `-p` / `-pF`）
4. 已有对应扩展文件：直接往里加，**不要**再起一份平行文件。
5. **后加载的同名 objecttype / model 会整份盖住先加载的**。同一 `objecttype` 的新动作加到**已声明该 objecttype 的那份**，不要在另一文件再声明同名 objecttype（后加载会把先加载的同名 objecttype 全部冲掉）。

### WC12：customActionModels 空指针

Windchill 12 上若在 `custom-actionModels.xml` 里 **硬 include 一长串**自定义 `*-actionModels.xml`，启动/菜单加载可能 **NPE**。

做法：把这些 include **从** `custom-actionModels.xml` **拿掉**，改用属性登记：

```text
xconfmanager --add com.ptc.netmarkets.util.misc.customActionModels=<path1>,<path2>,... -t codebase/wt.properties
xconfmanager -pF
```

路径相对 `codebase/`（如 `config/actions/ext/.../Xxx-actionModels.xml`）。`customActions` 侧同类问题可同样改走属性。改完核对 Property Report / 菜单是否恢复，勿把密码写进文档示例。

## 往菜单加一项

### 扩展文件里已有该 model

只在现有 `<model name="...">` 里加一行，不要整份重抄。

```xml
<model name="more parts actions" menufor="wt.part.WTPart">
  <action name="myAction" type="myType"/>
  ...
</model>
```

### 还没有该 model（要改 OOTB 菜单）

1. 从现场 OOTB 取出**完整** `<model name="...">...</model>`（缺一行会剪掉原菜单：剪切/复制/查看等一并消失）。
2. 贴进对应 `ext*actionModels.xml`（同名覆盖）。
3. 再插入自己的 `<action>`（常放最前 + `separator`）。

不要只写只有新动作的空 model。

## 如何找 model 名

1. 确认界面对象类型（部件 / 文件夹 / 工艺计划等）。
2. 在现场 `config/actions/` 搜 `menufor="wt...."` 或菜单英文名。
3. **右键菜单**与信息页「操作」下拉常常是**不同 model**，不要混。

常见 OOTB model（跨项目）：

| 界面 | model 名 | OOTB 文件（示意） |
|------|----------|-------------------|
| 文件夹浏览器右键 | `folder_context_menu_actions`（`menufor="wt.folder.SubFolder"`） | `FolderManagement-actionModels.xml` |
| 文件夹「新建」子菜单 | `folderbrowser_toolbar_new_submenu` | 同上 |
| 部件信息页「操作」 | `more parts actions` | Part 相关 actionModels |
| 工艺计划信息页工具栏 | `infoToolbarActionListMpmprocessplan` | MPM 相关 actionModels |

## windowType：本页 / 弹窗 / 浏览器新标签

`command` 的 `windowType` 只有「窗口」语义，**没有**浏览器 `_blank`（10.x～13.x 文档均未提供）：

| windowType | 效果 |
|------------|------|
| `page`（默认） | 当前内容区跳转 |
| `popup` | 非模态弹窗；`moreurlinfo` 带 height/width 时多为独立窗口 |
| `new` | 类似弹窗，但会把表单数据一并提交 |
| `no_content` | 忽略服务端响应；适合在点击手势里自己开页 |
| `wizard_step` / `normal` | 向导步骤 / 提交表单 |

`NmAction.getHyperlink()` 拼出的是普通 `<a href>`，**不带 `target`**。表格行上浏览器右键「在新标签页打开链接」对 Windchill 上下文链接通常无效；免定制替代只有 CTRL/SHIFT+右键。

**勿混**：「信息页内嵌自定义页签」（TabSet / JSP）≠「浏览器新标签 `_blank`」。

### 真要 `_blank` 时

| 方案 | 做法 | 说明 |
|------|------|------|
| **A. DataUtility → `UrlDisplayComponent.setTarget("_blank")`** | 列/图标渲染成真锚点 | **首选**：用户手势导航，不易被弹窗拦截 |
| **B. 菜单 onClick + 临时 `<a>.click()`** | `windowType="no_content"`，同步手势里开标签 | 操作下拉仍走 NmAction 时用；勿裸异步 `window.open` |
| **C. 表单 `target='_blank'` 再 submit** | 用户点击后再提交 | 报表类常见 |
| ~~页面 onload 自动 `window.open`~~ | — | ❌ 非用户手势，易被拦 |

方案 B：

```xml
<action name="openMyPage">
  <command url="netmarkets/jsp/ext/.../xxx.jsp"
           windowType="no_content"
           onClick="openMyPageInNewTab(event)"/>
</action>
```

- `onClick` 只能是**一次函数调用**（勿分号、勿 `return`）；JS 挂公共 jsfrag / begin 自定义片段。
- 同步手势内：从已生成的 `href` 取 URL → 临时 `<a target="_blank" rel="noopener">` → `click()` → 移除；或 `window.open(url, '_blank')` **不要**传 width/height 等 features（带了易变弹窗）。
- 勿 Ajax / `setTimeout` 后再开。

方案 A：

```java
UrlDisplayComponent component = new UrlDisplayComponent(null, null, linkURL, nmAction.getIcon());
component.setToolTip(nmAction.getToolTip());
component.setTarget("_blank");
return component;
```

## 显示名（RB）

`objecttype` 的 `resourceBundle` → `*RB` / `*_zh_CN` / `*_en_US`。  
key：`{objecttype}.{action}.{description|title|tooltip|icon|moreurlinfo}`。

```java
@RBEntry("My action label")
public static final String MY_ACTION_DES = "myType.myAction.description";
```

改完编译资源类。文件编码与现网 Java/RB 约定一致（以当前仓为准）。

### 文字显示走哪条路（不一致，易踩）

| 场景 | 显示文字来源 | 缺失后果 |
|---|---|---|
| 一般 action / 菜单项 | `codebase/action*.properties`，key `{objecttype}.{action}.description` | **菜单项出来但没文字** |
| 顶层导航 Tab | **RB**，key `object.{model 名}.description` | Tab 没名字 |
| 信息页里的 Tab / 内容 | RB，key `object.{model 名}.description` | 同上 |

**排查**：改完不重启前先确认对应 properties/RB 条目存在，再怀疑 model 挂载。

多语言：`action_<locale>.properties`，非英文 locale 建议转成平台约定的转义形式（跟现场既有条目保持一致），并且**默认 `action.properties` 要同步改**，只改 locale 文件不生效。

## 导航层级：Tab / 子导航 / 工具栏

```
navigator            → Tab 层（用 <submodel> 挂各 Tab model）
main navigation      → 顶层导航（home / product / project …）
<tab> navigation     → 某个 Tab 内的导航条
```

| 动作 | XML 位置 | 注意 |
|---|---|---|
| 加顶层导航项 | `main navigation` model 里加 `<action name="x" type="navigation"/>` | 需在 actions.xml 有对应 `objecttype="navigation"` |
| 加子导航 | 新建 `<model name="xxx navigation">`，model 名 = 上层 action 名 + `" navigation"` | 写 `defaultActionName` / `defaultActionType` 指定默认项 |
| 加 Tab | `navigator` model 里加 `<submodel name="..."/>` | Tab 的**描述走 RB**；Tab 内 navigation bar 的 action **必须带 JSP url** |

子导航默认项：

```xml
<model name="xxx navigation" defaultActionName="firstItem" defaultActionType="myType">
  <action name="firstItem" type="myType"/>
  <action name="secondItem" type="myType"/>
</model>
```

Tab 描述的 RB（与一般菜单项不同，走 `object.` 前缀）：

```java
@RBEntry("我的页签")
public static final String MY_TAB_DES = "object.xxx navigation.description";
```

信息页的 Tab 体系另有一套规则（定制菜单 / TabSet / 内容三层），见 [info-page.md](info-page.md)。

## 不重启刷新

改完 actions / actionModels 想立刻验证，不必重启 MethodServer：

```bash
windchill com.ptc.netmarkets.util.misc.NmActionServiceHelper
```

UI 入口：Navigator → Customization → Reports → **Reload Action(s)**。

其余配置（xconf、RB、组件类）仍需重启，见 [deploy-activation.md](deploy-activation.md)。

## Filter

写在**动作定义**的 `includeFilter` 上，不要挂整份 model（会误伤其它菜单项）。

两个动作即使同一 JSP，显示条件不同 → **拆两个 action、各挂 Filter**。把「仅某文件夹可见」的 Filter 误挂到「部件上也要用的」同一 action 上，会把部件菜单一起藏掉。

```java
public class XxxFilter extends DefaultSimpleValidationFilter {
  public UIValidationStatus preValidateAction(UIValidationKey key, UIValidationCriteria criteria) {
    Object obj = criteria.getContextObject().getObject();
    // 符合 → ENABLED；否则 → HIDDEN。异常 → HIDDEN + 日志，勿抛给用户
  }
}
```

xconf（`selector` 必须等于 XML 里的 `includeFilter name`）：

```xml
<Service context="default" name="com.ptc.core.ui.validation.SimpleValidationFilter"
         targetFile="codebase/service.properties">
  <Option requestor="java.lang.Object"
          serviceClass="com.example.validators.XxxFilter"
          selector="XxxFilter"/>
</Service>
```

改后 `xconfmanager -p` + 重启 Method Server。

## 清单

1. 确认界面 → 找到 model 名与完整 OOTB XML  
2. 动作加到已有 objecttype 的那份 `ext*-actions.xml`（勿重复声明同名 objecttype）  
3. model：已有则加一行；没有则拷完整 model 再加动作  
4. 新文件：改 `custom-*.xml` include，或（WC12 长列表易 NPE 时）走 `customActionModels` / `customActions` 属性  
5. RB；需要则 Filter + xconf  
6. 编译 → xconf 合并 → 清缓存/重启  
