# 选择器（Picker）扩展

Picker **优先用 OOTB 组件拼装，不要自建**。需要定制时只有两处可改：搜索条件集（`pickerAttributes.xml`）与回调函数。

## OOTB 组件一览

| 标签 | taglib | 用途 |
|---|---|---|
| `wctags:userPicker` | `tagdir="/WEB-INF/tags"` prefix `wctags` | 选用户 |
| `wctags:organizationPicker` | 同上 | 选组织 |
| `wctags:contextPicker` | 同上 | 选上下文 |
| `wctags:itemPicker` | 同上 | 选业务对象（最常用，可定制） |
| `wctags:itemMasterPicker` | 同上 | 选 Master |
| `p:typePicker` | `uri="http://www.ptc.com/windchill/taglib/picker"` prefix `p` | 选类型 |
| `jca:participantPicker` | `.../taglib/components` prefix `jca` | 选 User / Group / Organization |

```jsp
<%@ taglib prefix="wctags" tagdir="/WEB-INF/tags" %>
<%@ taglib prefix="jca" uri="http://www.ptc.com/windchill/taglib/components" %>
```

`typePicker` 用 `<p:pickerParam name="format" value="dropdown|table|tree"/>` 选形态，`mode` 取 `CREATE` / `EDIT` / `SEARCH` / `VIEW`。

## 定制 Item Picker 的搜索条件

搜索条件集在 `$WT_HOME/codebase/pickerAttributes.xml`：

```xml
<ComponentID id="myPartPicker">
  <ObjectType id="wt.part.WTPart">
    <SearchCriteriaAttributes>
      <Attributes>
        <Name>number</Name>
        <DisplayName>MY_NUMBER_LABEL</DisplayName>
        <IsSearchable>true</IsSearchable>
      </Attributes>
      <Attributes>
        <Name>name</Name>
        <DisplayName>MY_NAME_LABEL</DisplayName>
        <IsSearchable>true</IsSearchable>
      </Attributes>
    </SearchCriteriaAttributes>
  </ObjectType>
</ComponentID>
```

- `<Name>` 必须是**模型属性名或 IBA 逻辑名**，用 [debug-urls.md](debug-urls.md) 的 Property Report 核对，不要凭记忆写。
- `<DisplayName>` 是 **RB 里的 key**，需在对应资源类里已存在，否则弹窗里显示空白。
- `<ComponentID id>` 即标签里的 `componentId`。

JSP：

```jsp
<wctags:itemPicker id="myPicker" label="选择零件"
        pickerTitle="选择零件" showVersion="false"
        objectType="wt.part.WTPart" showTypePicker="false"
        componentId="myPartPicker" pickerCallback="myPickerCallback"/>
```

常用属性：

| 属性 | 说明 |
|---|---|
| `componentId` | 对应 `pickerAttributes.xml` 里的 `<ComponentID id>` |
| `objectType` | 支持 `WCTYPE\|<基类>\|<软类型>` 形式逐级限定 |
| `multiselect="true"` | 多选 |
| `inline="true"` | 只渲染选择器本体，不带输入框和按钮 |
| `pickerCallback` | 父页面的 JS 回调函数名 |

## 回调函数：两种签名不一样（高频坑）

| 来源 | 签名 | 回填方式 |
|---|---|---|
| **Picker 标签** | `fn(objects, pickerID)` | `document.getElementByById(pickerID + "$label$")` 与 `+ "$label$___old"` |
| **Picker DataUtility** | `fn(objects, pickerID, attr, displayFieldId)` | hidden 域回填 `oid`，显示域回填 `name` |

Picker DataUtility 那条见 [ui-components.md](ui-components.md)。

## 自定义按钮 + 独立弹窗页

不用 picker 标签自带的输入框与按钮时：

1. 父页自己画输入框和按钮，`window.open('/Windchill/ptc1/<路径>?portlet=poppedup', …)`。
   `portlet=poppedup` 让该页不渲染导航栏和完整 Windchill 外框。
2. 被打开的 picker 页用 `inline="true"`，并改用 `beginWizard.jspf`（同样是"不渲染外框"的那种 include）。
3. 回调函数写在**父页面**上，函数名填进 `pickerCallback`。

## 排查

| 症状 | 先查 |
|---|---|
| 弹窗里字段标题空白 | `<DisplayName>` 对应的 RB key 不存在 |
| 搜索条件不生效 | `componentId` 与 `pickerAttributes.xml` 的 `<ComponentID id>` 不一致 |
| 查不到某种类型 | `objectType` 少了软类型段，用 `WCTYPE\|基类\|软类型` 补全 |
| 回调没触发 | 函数名与 `pickerCallback` 不一致；或两种签名用混了 |
| 弹窗带完整导航栏 | 缺 `portlet=poppedup` |

---
来源：PTC《WC10 Client Customization-2》p85-105 / p174。taglib URI 与属性名随版本可能变化，以现场 `WEB-INF/tags` 与 javadoc 为准。
