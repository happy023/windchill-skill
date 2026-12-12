# 向导（Wizard）扩展

向导 = 一个 body JSP 声明若干 step + 每个 step 一个 action + 收尾一个 FormProcessor。

**最容易错的三处**：JSP 用错 include、裸 input 的 name 格式、`preloadWizardPage` 语义。动手前先看这三条。

## JSP 骨架（用错 include 直接白屏）

向导 body **不能用 `begin.jspf`**，必须用向导专用两个：

```jsp
<%@ taglib prefix="jca" uri="http://www.ptc.com/windchill/taglib/components" %>
<%@ include file="/netmarkets/jsp/components/beginWizard.jspf" %>
<%@ include file="/netmarkets/jsp/components/includeWizBean.jspf" %>

<jca:wizard title="创建零件">
  <jca:wizardStep action="setPartAttribute" type="myWizardType" label="录入属性"/>
</jca:wizard>

<%@ include file="/netmarkets/jsp/util/end.jspf" %>
```

- `beginWizard.jspf` ≈ 普通页的 `begin.jspf`；`includeWizBean.jspf` 负责把 wizard 请求送到服务端，**不能省**。
- 收尾仍是普通的 `end.jspf`。
- **step 页也是独立 JCA 页**：同样要 `beginWizard.jspf` + `includeWizBean.jspf` + `end.jspf`，不是被内联的片段。

## 动作定义

```xml
<objecttype name="myWizardType" resourceBundle="com.example.resource.MyRB">
  <!-- 入口：决定跑哪个 FormProcessor -->
  <action name="createPart">
    <command windowType="popup"
             class="com.example.wizard.CreatePartProcess"
             method="execute"
             url="netmarkets/jsp/ext/createPart.jsp"/>
  </action>

  <!-- step 页：可以是 JSP，也可以直接挂 MVC 组件 -->
  <action name="showMvc" >
    <component windowType="wizard_step" name="netmarkets.project.list.table"/>
  </action>
  <action name="showJsp" preloadWizardPage="false">
    <command windowType="wizard_step" url="netmarkets/jsp/ext/showJsp.jsp"/>
  </action>
</objecttype>
```

`<jca:wizardStep>` 的 `action` / `type` 必须与 actions.xml 里的 action 名和 objecttype 名一致。

## preloadWizardPage：step 之间传值

| 情况 | 行为 |
|---|---|
| 默认（不写） | 打开向导时**所有 step 一次性 preload** 到 servlet；上一步改的值，下一步拿不到 |
| `preloadWizardPage="false"` | 进入该 step 前先刷新 `NmCommandBean`，能读到前面 step 的改动 |

**只生效一次**：退回上一步再改值前进，不会重新加载。想反复联动就别指望它。

## 读上一步的值

用 wrapper tag 时引擎自动拼好 name，FormProcessor 里直接读：

```java
HashMap<String,String> map = bean.getText();
```

用裸 HTML `<input>` 时**必须**按下面格式命名，否则 `NmCommandBean` 读不到：

```text
null___<属性名>___textbox
null___<属性名>___combobox
```

key 里含 `null` 前缀是正常的，匹配时用 `contains` / `indexOf` 判断属性名，不要全等。

## FormProcessor 取上下文

```java
public class CreatePartProcess extends DefaultObjectFormProcessor {
    public FormResult doOperation(NmCommandBean bean, List list) throws WTException {
        FormResult result = new FormResult();
        try {
            WTPart part = WTPart.newWTPart();
            HashMap<String,String> text = bean.getText();
            for (String key : text.keySet()) {
                if (key.contains("number"))      part.setNumber(text.get(key));
                else if (key.contains("name"))   part.setName(text.get(key));
            }
            part.setContainer(bean.getContainer());     // 容器从入口处带进来
            PersistenceHelper.manager.save(part);
        } catch (WTException e) {
            result.setStatus(FormProcessingStatus.FAILURE);
            return result;
        }
        result.setStatus(FormProcessingStatus.SUCCESS);
        return result;
    }
}
```

| 取值 | API |
|---|---|
| 文本框内容 | `bean.getText()`（key 见上节命名规则） |
| 上下文容器 | `bean.getContainer()` |
| 入口处选中的对象 | `bean.getNmOidSelectedInOpener()` |
| 命令行主对象 | `bean.getNmCommandBean().getPrimaryOid().getRefObject()` |

必须返回 `FormResult` + `FormProcessingStatus`；返回 `FAILURE` 才会走 wizard 的错误分支。

## ajax：向导跑完后刷新什么

写在**入口 action** 上：

| 值 | 效果 |
|---|---|
| `page` | 整页刷新（等价于不写 `ajax`） |
| `component` | 刷新发起该向导的那张表 |
| `row` | 刷新选中行 |

`<command>` 上的 `ajax` 与 `windowType` 是两件事：`windowType` 管怎么开页，`ajax` 管跑完刷哪。

## 排查

| 症状 | 先查 |
|---|---|
| 页面白屏 / 没有 wizard 框架 | 用了 `begin.jspf` 而非 `beginWizard.jspf` + `includeWizBean.jspf` |
| step 取不到上一步的值 | 加 `preloadWizardPage="false"`；确认只走了一次 |
| 裸 input 的值读不到 | name 是否为 `null___<属性名>___textbox` |
| 跑完页面没刷新 | 入口 action 上缺 `ajax="component"` 或 `"row"` |
| 拿不到入口选中的对象 | `bean.getNmOidSelectedInOpener()`，不是 `getText()` |

---
来源：PTC《WC10 Client Customization-2》p56-83。`preloadWizardPage` 与 `null___` 命名来自 WC10 课件，跨版本行为以现场为准；wrapper tag 用法见 [ui-components.md](ui-components.md)。
