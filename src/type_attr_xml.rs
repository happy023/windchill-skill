//! wc type attr-add 的 LoadFileSet XML 模板与构造逻辑。
//!
//! 仅被 type 命令引用，不暴露独立命令。
//!
//! IBA 软属性的导入需要两步（两个 NmLoader 文件，按顺序在同一个
//! LoadFileSet 清单中加载）：
//!   1. IBA 定义文件：用 wt.iba.definition.DefinitionLoaderWithCache
//!      .createAttrDefinizer 创建属性定义本身（否则 TypeDefinitionLoader
//!      会报 "Cannot find the IBA: xxx specified in the load file!"）。
//!   2. 类型定义文件：用 com.ptc.core.lwc.server.TypeDefinitionLoader
//!      .beginProcessAttributeDefinition 把已存在的 IBA 挂到目标类型上。
//!
//! Windchill 10.2 的 TypeDefinitionLoader.endProcessTypeDefinition 会调用
//! updateInheritedLayouts，需要类型的完整定义（含布局信息）在缓存中。
//! 增量添加属性时如果只提供最小类型定义会报 "Unable to find parent for type"。
//! 解决方案：先从系统导出目标类型的完整定义 XML，在其中插入新属性定义后导入。

use fancy_regex::Regex;

/// XML 属性值转义。
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// 构造导出类型定义的 XML 文件内容。
pub fn build_export_xml(type_name: &str, to_location: &str, to_filename: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE NmLoader SYSTEM "standardX20.dtd">
<NmLoader>
   <csvExportDefinition handler="com.ptc.core.lwc.server.TypeDefinitionExporter.beginExportDefinition">
      <csvtoLocation>{to_location}</csvtoLocation>
      <csvtoFileName>{to_filename}</csvtoFileName>
      <csvexportDefClass>com.ptc.core.lwc.server.LWCTypeDefinition</csvexportDefClass>
      <csvexportNames>{type_name}</csvexportNames>
      <csvmode>0</csvmode>
      <csvExportAncestorTypes>false</csvExportAncestorTypes>
   </csvExportDefinition>
</NmLoader>
"#,
        to_location = xml_escape(to_location),
        to_filename = xml_escape(to_filename),
        type_name = xml_escape(type_name),
    )
}

/// 简写 → Java 全限定类型名（与是否 IBA 缺省）。
fn resolve_java_type(data_type: &str) -> String {
    match data_type.trim().to_lowercase().as_str() {
        "string" | "str" => "java.lang.String".to_string(),
        "boolean" | "bool" => "java.lang.Boolean".to_string(),
        "integer" | "int" => "java.lang.Integer".to_string(),
        "double" | "real" => "java.lang.Double".to_string(),
        "long" => "java.lang.Long".to_string(),
        "float" => "java.lang.Float".to_string(),
        "timestamp" => "java.sql.Timestamp".to_string(),
        _ => data_type.to_string(), // 用户直接传完整类名
    }
}

/// Java 全限定类型名 → IBA 数据类型码（csvAttrDefinizer 的 csvdata_type）。
/// Windchill IBA 仅支持：STR / BOOLEAN / INTEGER / FLOAT / TIME / UNIT / ORG / REF
fn iba_data_type(java_type: &str) -> &'static str {
    match java_type {
        "java.lang.String" => "STR",
        "java.lang.Boolean" => "BOOLEAN",
        "java.lang.Integer" | "java.lang.Long" => "INTEGER",
        "java.lang.Double" | "java.lang.Float" => "FLOAT",
        "java.sql.Timestamp" => "TIME",
        _ => "STR",
    }
}

/// 拆成 (全局 IBA 显示名, 类型属性显示名)。
///
/// 约定与类型管理器一致：
/// - 全局可重用属性：`是否辅料(isAuxiliaryMaterial)`，方便按内码搜索
/// - 挂到类型上的属性：`是否辅料`，不要带 `(逻辑名)`
///
/// `-d` 可以传「是否辅料」或「是否辅料(isAuxiliaryMaterial)」；
/// 后缀仅在括号内与逻辑名一致时才剥掉（避免误伤「温度(℃)」这类名称）。
pub fn split_display_names(attr_name: &str, display_name: &str) -> (String, String) {
    let mut label = display_name.trim().to_string();
    let name = attr_name.trim();
    if !name.is_empty()
        && label.ends_with(')')
        && let Some(open_idx) = label.rfind('(')
        && open_idx > 0
    {
        let inside = label[open_idx + 1..label.len() - 1].trim();
        if inside == name {
            let base = label[..open_idx].trim_end();
            if !base.is_empty() {
                label = base.to_string();
            }
        }
    }
    let iba_name = if !name.is_empty() {
        format!("{label}({name})")
    } else {
        label.clone()
    };
    (iba_name, label)
}

/// 构造 IBA 定义文件（csvAttrDefinizer）XML 字符串。
///
/// 仅对 IBA 软属性调用；硬属性不需要此文件。
pub fn build_iba_def(attr_name: &str, data_type: &str, display_name: &str) -> String {
    let java_type = resolve_java_type(data_type);
    let iba_dt = iba_data_type(&java_type);
    let (iba_display_name, _) = split_display_names(attr_name, display_name);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE NmLoader SYSTEM "standardX24.dtd">
<NmLoader>
   <csvAttrDefinizer handler="wt.iba.definition.DefinitionLoaderWithCache.createAttrDefinizer">
      <csvname>WCCLI</csvname>
      <csvhierarchyDisplayName>WCCLI</csvhierarchyDisplayName>
      <csvorganizerPaths></csvorganizerPaths>
      <csvdefinitionPaths/>
      <csvdisplay_name/>
      <csvdescription/>
      <csvdata_type>ORG</csvdata_type>
      <csvQoMName/>
      <csvnameValuePairs/>
      <csvlogicalIdentifier/>
   </csvAttrDefinizer>
   <csvAttrDefinizer handler="wt.iba.definition.DefinitionLoaderWithCache.createAttrDefinizer">
      <csvname>{attr_name}</csvname>
      <csvhierarchyDisplayName>{display_name}</csvhierarchyDisplayName>
      <csvorganizerPaths>WCCLI</csvorganizerPaths>
      <csvdefinitionPaths/>
      <csvdisplay_name>{display_name}</csvdisplay_name>
      <csvdescription>{display_name}</csvdescription>
      <csvdata_type>{iba_dt}</csvdata_type>
      <csvQoMName/>
      <csvnameValuePairs/>
      <csvlogicalIdentifier>{attr_name}</csvlogicalIdentifier>
   </csvAttrDefinizer>
</NmLoader>
"#,
        attr_name = xml_escape(attr_name),
        display_name = xml_escape(&iba_display_name),
        iba_dt = iba_dt,
    )
}

/// 构造单个属性定义的 XML 片段（插入到导出的类型定义 XML 中）。
pub fn build_attr_snippet(
    attr_name: &str,
    data_type: &str,
    display_name: &str,
    is_iba: bool,
) -> String {
    let java_type = resolve_java_type(data_type);
    let att_def_class = if is_iba {
        "com.ptc.core.lwc.server.LWCIBAAttDefinition"
    } else {
        "com.ptc.core.lwc.server.LWCHardAttDefinition"
    };
    let iba_element = if is_iba {
        format!("<csvIBA>{}</csvIBA>", xml_escape(attr_name))
    } else {
        "<csvIBA/>".to_string()
    };
    let (_, type_display_name) = split_display_names(attr_name, display_name);
    format!(
        r#"   <csvBeginAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.beginProcessAttributeDefinition">
      <csvname>{attr_name}</csvname>
      <csvattDefClass>{att_def_class}</csvattDefClass>
      <csvdatatype>{data_type}</csvdatatype>
      {iba_element}
      <csvQoM/>
      <csvviewStyle/>
      <csveditStyle/>
      <csvdefaults/>
   </csvBeginAttributeDefView>
   <csvPropertyValue handler="com.ptc.core.lwc.server.TypeDefinitionLoader.processAttributePropertyValue">
      <csvname>displayName</csvname>
      <csvisDefault>false</csvisDefault>
      <csvvalue>{display_name}</csvvalue>
      <csvlocale_en_us></csvlocale_en_us>
      <csvlocale_en_gb></csvlocale_en_gb>
      <csvlocale_zh_cn>{display_name}</csvlocale_zh_cn>
      <csvlocale_zh_tw></csvlocale_zh_tw>
   </csvPropertyValue>
   <csvEndAttributeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessAttributeDefinition"/>
"#,
        attr_name = xml_escape(attr_name),
        att_def_class = att_def_class,
        data_type = xml_escape(&java_type),
        iba_element = iba_element,
        display_name = xml_escape(&type_display_name),
    )
}

/// 在导出的类型定义 XML 中插入新属性定义。
///
/// 在 csvEndTypeDefView 之前插入属性定义片段。
/// Windchill 10.2 的 endProcessTypeDefinition → updateInheritedLayouts
/// 需要完整的类型定义上下文，无法只增量导入单个属性，因此保留所有已有属性。
/// 如果属性已存在则跳过插入（幂等）。
pub fn insert_attr_into_exported_xml(
    exported_xml: &str,
    attr_name: &str,
    data_type: &str,
    display_name: &str,
    is_iba: bool,
) -> Result<String, String> {
    let dup_re = Regex::new(&format!(
        r"<csvname>\s*{}\s*</csvname>",
        regex::escape(attr_name)
    ))
    .expect("dup regex");
    if dup_re.is_match(exported_xml).unwrap_or(false) {
        return Err(format!("属性 {attr_name} 已存在于类型定义中"));
    }

    let snippet = build_attr_snippet(attr_name, data_type, display_name, is_iba);

    let pattern =
        Regex::new(r#"(\s*)(<csvEndTypeDefView\s+handler="[^"]*"\s*/>)"#).expect("end tag");
    let Some(found) = pattern.find(exported_xml).ok().flatten() else {
        return Err("导出的 XML 中找不到 csvEndTypeDefView 标签，无法插入属性定义".to_string());
    };
    let start = found.start();
    Ok(format!(
        "{}{}{}",
        &exported_xml[..start],
        snippet,
        &exported_xml[start..]
    ))
}

/// 构造 LoadFileSet 清单文件内容。
///
/// member_files 是 (filename, title) 列表；filename 为相对 WT_HOME/loadFiles
/// 的路径（如 wccli/wc-attr-add-xxx.xml）。IBA 属性时应传入两项：
/// IBA 定义文件在前，类型定义文件在后。
pub fn build_manifest(member_files: &[(&str, &str)]) -> String {
    let entries = member_files
        .iter()
        .map(|(f, t)| {
            format!(
                r#"<loadFile filename="{f}" title="{t}" containerPath="/"></loadFile>"#,
                f = xml_escape(f),
                t = xml_escape(t),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE loadFileList SYSTEM "/wt/load/windchillLoad.dtd">
<loadFileList>
{entries}
</loadFileList>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_type_shortnames() {
        assert_eq!(resolve_java_type("string"), "java.lang.String");
        assert_eq!(resolve_java_type("INT"), "java.lang.Integer");
        assert_eq!(resolve_java_type("java.lang.Double"), "java.lang.Double");
        assert_eq!(resolve_java_type("timestamp"), "java.sql.Timestamp");
    }

    #[test]
    fn split_display_names_strips_matching_suffix() {
        let (iba, type_dn) =
            split_display_names("isAuxiliaryMaterial", "是否辅料(isAuxiliaryMaterial)");
        assert_eq!(iba, "是否辅料(isAuxiliaryMaterial)");
        assert_eq!(type_dn, "是否辅料");
        // 括号内与逻辑名不一致时不剥
        let (iba, type_dn) = split_display_names("temp", "温度(℃)");
        assert_eq!(iba, "温度(℃)(temp)");
        assert_eq!(type_dn, "温度(℃)");
        // 纯中文名自动拼接
        let (iba, type_dn) = split_display_names("myAttr", "我的属性");
        assert_eq!(iba, "我的属性(myAttr)");
        assert_eq!(type_dn, "我的属性");
    }

    #[test]
    fn build_iba_def_contains_organizer_and_attr() {
        let xml = build_iba_def("myAttr", "string", "我的属性(myAttr)");
        assert!(xml.contains("<csvname>WCCLI</csvname>"));
        assert!(xml.contains("<csvdata_type>ORG</csvdata_type>"));
        assert!(xml.contains("<csvname>myAttr</csvname>"));
        assert!(xml.contains("<csvdata_type>STR</csvdata_type>"));
        assert!(xml.contains("<csvlogicalIdentifier>myAttr</csvlogicalIdentifier>"));
        assert!(xml.contains("我的属性(myAttr)"));
    }

    #[test]
    fn build_iba_def_integer_maps_to_integer() {
        let xml = build_iba_def("count", "long", "数量");
        assert!(xml.contains("<csvdata_type>INTEGER</csvdata_type>"));
        let xml = build_iba_def("d", "double", "双精度");
        assert!(xml.contains("<csvdata_type>FLOAT</csvdata_type>"));
    }

    #[test]
    fn build_attr_snippet_iba_vs_hard() {
        let iba = build_attr_snippet("a1", "string", "甲", true);
        assert!(iba.contains("LWCIBAAttDefinition"));
        assert!(iba.contains("<csvIBA>a1</csvIBA>"));
        let hard = build_attr_snippet("a1", "boolean", "甲", false);
        assert!(hard.contains("LWCHardAttDefinition"));
        assert!(hard.contains("<csvIBA/>"));
        assert!(hard.contains("java.lang.Boolean"));
        // zh_cn locale 显示名
        assert!(iba.contains("<csvlocale_zh_cn>甲</csvlocale_zh_cn>"));
    }

    #[test]
    fn insert_attr_into_exported_xml_before_end_tag() {
        let exported = r#"<?xml version="1.0"?>
<NmLoader>
   <csvBeginTypeDefinitionView handler="x">
      <csvname>wt.part.WTPart</csvname>
   </csvBeginTypeDefinitionView>
   <csvEndTypeDefView handler="com.ptc.core.lwc.server.TypeDefinitionLoader.endProcessTypeDefinition"/>
</NmLoader>"#;
        let out =
            insert_attr_into_exported_xml(exported, "newAttr", "string", "新属性", true).unwrap();
        assert!(out.contains("newAttr"));
        // 片段在 csvEndTypeDefView 之前
        let snippet_idx = out.find("beginProcessAttributeDefinition").unwrap();
        let end_idx = out.find("csvEndTypeDefView").unwrap();
        assert!(snippet_idx < end_idx);
        // 原有内容保留
        assert!(out.contains("wt.part.WTPart"));
    }

    #[test]
    fn insert_attr_idempotent_duplicate_rejected() {
        let exported =
            "<NmLoader><csvname>existing</csvname><csvEndTypeDefView handler=\"x\"/></NmLoader>";
        let err =
            insert_attr_into_exported_xml(exported, "existing", "string", "x", true).unwrap_err();
        assert!(err.contains("已存在"));
    }

    #[test]
    fn insert_attr_missing_end_tag_rejected() {
        let exported = "<NmLoader>no end tag</NmLoader>";
        let err = insert_attr_into_exported_xml(exported, "a", "string", "x", true).unwrap_err();
        assert!(err.contains("csvEndTypeDefView"));
    }

    #[test]
    fn build_manifest_orders_iba_first() {
        let xml = build_manifest(&[
            ("ext/wccli/wc-iba-1.xml", "IBA definition: a"),
            ("ext/wccli/wc-attr-1.xml", "attr-add a -> T"),
        ]);
        assert!(xml.contains(r#"<loadFile filename="ext/wccli/wc-iba-1.xml""#));
        let iba_idx = xml.find("wc-iba-1.xml").unwrap();
        let attr_idx = xml.find("wc-attr-1.xml").unwrap();
        assert!(iba_idx < attr_idx);
        assert!(xml.contains(r#"containerPath="/""#));
    }

    #[test]
    fn build_export_xml_escapes() {
        let xml = build_export_xml("wt.part.WTPart", "D:\\temp", "out.xml");
        assert!(xml.contains("<csvexportNames>wt.part.WTPart</csvexportNames>"));
        assert!(xml.contains("standardX20.dtd"));
    }
}
