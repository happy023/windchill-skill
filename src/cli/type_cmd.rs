//! `wc type`：查询 Windchill 建模对象（类型）信息 + LoadFileSet 属性导入。

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::credentials;
use crate::error::{WcError, WcResult};
use crate::guard;
use crate::helper;
use crate::output;
use crate::remote;
use crate::session;
use crate::type_attr_xml as xml;

fn helper_error(e: helper::HelperError) -> WcError {
    WcError::msg(e.0)
}

/// 统一输出 type 命令的结果（返回 (负载, 是否成功)）。
fn type_result_payload(p: &crate::config::Profile, action: &str, r: &Value) -> (Value, bool) {
    let payload = &r["payload"];
    if r["ok"].as_bool() == Some(true) {
        let mut data = serde_json::Map::new();
        data.insert("profile".into(), json!(p.name));
        data.insert("ok".into(), json!(true));
        data.insert("action".into(), json!(action));
        if let Value::Object(rest) = payload {
            data.extend(rest.clone());
        }
        data.insert("helper".into(), r["deploy"]["status"].clone());
        (Value::Object(data), true)
    } else {
        let error = if payload.is_object() {
            payload.get("error").cloned().unwrap_or(Value::Null)
        } else {
            payload.clone()
        };
        (
            json!({
                "profile": p.name,
                "ok": false,
                "action": action,
                "error": error,
                "trace": if payload.is_object() { payload.get("trace").cloned().unwrap_or(Value::Null) } else { Value::Null },
            }),
            false,
        )
    }
}

/// `wc type list` 核心。
pub fn list_payload(
    limit: i64,
    as_user: Option<&str>,
    password: Option<&str>,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let password = match as_user {
        Some(user) => Some(credentials::require_as_password(user, password)?),
        None => None,
    };
    let limit_str = limit.to_string();
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &["type-list", &limit_str],
        &p,
        false,
        helper::INVOKE_TIMEOUT,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(type_result_payload(
        &p,
        &format!("type list (limit={limit})"),
        &r,
    ))
}

/// `wc type show` 核心。
pub fn show_payload(
    class_name: &str,
    as_user: Option<&str>,
    password: Option<&str>,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let password = match as_user {
        Some(user) => Some(credentials::require_as_password(user, password)?),
        None => None,
    };
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &["type-show", class_name],
        &p,
        false,
        helper::INVOKE_TIMEOUT,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(type_result_payload(
        &p,
        &format!("type show {class_name}"),
        &r,
    ))
}

/// `wc type data` 核心。
#[allow(clippy::too_many_arguments)]
pub fn data_payload(
    class_name: &str,
    where_clause: Option<&str>,
    limit: i64,
    as_user: Option<&str>,
    password: Option<&str>,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let password = match as_user {
        Some(user) => Some(credentials::require_as_password(user, password)?),
        None => None,
    };
    let channel = session::open_channel(&p)?;
    // where/limit 走命名参数：空 where 直接不传，避免 windchill.exe
    // 丢弃空占位参数导致位置错位（limit 被当成 where）
    let limit_str = limit.to_string();
    let mut helper_args = vec!["type-data", class_name, "--limit", &limit_str];
    let where_owned: String;
    if let Some(w) = where_clause {
        where_owned = w.to_string();
        helper_args.push("--where");
        helper_args.push(&where_owned);
    }
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &helper_args,
        &p,
        false,
        helper::INVOKE_TIMEOUT,
        as_user,
        password.as_deref(),
    );
    channel.close();
    let r = r.map_err(helper_error)?;
    Ok(type_result_payload(
        &p,
        &format!("type data {class_name}"),
        &r,
    ))
}

fn resolve_admin(
    p: &crate::config::Profile,
    admin_user_override: Option<&str>,
) -> WcResult<String> {
    let admin = admin_user_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if p.admin_user.trim().is_empty() {
                None
            } else {
                Some(p.admin_user.trim().to_string())
            }
        });
    admin.ok_or_else(|| {
        WcError::msg(
            "未指定 Windchill 站点管理员。请用 --admin-user 指定，或在 profile 中添加 admin_user 字段。",
        )
        .with_code(2)
    })
}

/// `wc type attr-add` 核心：LoadFileSet 导入给已有类型增量添加属性。
///
/// 解决 Windchill 10.2 updateInheritedLayouts 报错的完整流程：
/// 1. 导出目标类型的完整定义 XML（含布局等完整信息）
/// 2. 下载导出的 XML（Windchill 会把大类型定义分割成 _0,_1,_2,_3）
/// 3. 在导出的 XML 中插入新属性定义（csvEndTypeDefView 之前）
/// 4. IBA 软属性额外生成 IBA 定义文件
/// 5. 上传修改后的类型定义文件 + IBA 定义文件 + 清单文件
/// 6. 执行 LoadFileSet 导入
#[allow(clippy::too_many_arguments)]
pub fn attr_add_payload(
    type_name: &str,
    attr_name: &str,
    data_type: &str,
    display_name: &str,
    iba: bool,
    admin_user_override: Option<&str>,
    admin_password: Option<&str>,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let admin = resolve_admin(&p, admin_user_override)?;
    let admin_password = credentials::require_as_password(&admin, admin_password)?;
    let admin_password = remote::sh_quote(&p.os, &admin_password);
    guard::require_write_confirm(
        &format!("type attr-add {attr_name} → {type_name} (管理员 {admin})"),
        p.protected,
        &p.name,
        yes,
        force,
    )?;

    let uid = uuid::Uuid::new_v4().simple().to_string();
    let loadfiles_dir = remote::join(&p.os, &[&p.wt_home, "loadFiles", "ext", "wccli"]);

    // 远端导出目录和文件名（csvtoLocation 必须用绝对路径）
    let export_dir = format!("{}\\temp", p.wt_home);
    let export_filename = format!("wc-export-{uid}.xml");
    let export_cmd_filename = format!("wc-export-cmd-{uid}.xml");
    let remote_export_cmd_xml = remote::join(
        &p.os,
        &[
            &p.wt_home,
            "loadFiles",
            "ext",
            "wccli",
            &export_cmd_filename,
        ],
    );

    let type_def_rel = format!("ext/wccli/wc-attr-{uid}.xml");
    let iba_def_rel = format!("ext/wccli/wc-iba-{uid}.xml");

    // 本地临时文件（finally 清理）
    let mut local_files: Vec<PathBufCleanup> = Vec::new();

    // 生成导出命令 XML
    let export_cmd_xml = xml::build_export_xml(type_name, &export_dir, &export_filename);
    let local_export_cmd = write_temp_xml("wc-export-cmd-", &export_cmd_xml)?;
    local_files.push(PathBufCleanup(local_export_cmd.path().to_path_buf()));

    let channel = session::open_channel(&p)?;
    let result: WcResult<(Value, bool)> = (|| {
        // 确保 loadFiles/ext/wccli/ 目录存在
        channel.exec(&remote::mkdir_cmd(&p.os, &loadfiles_dir), None);

        // 上传导出命令 XML
        channel
            .upload(
                &local_export_cmd.path().to_string_lossy(),
                &remote_export_cmd_xml,
            )
            .map_err(|e| WcError::msg(format!("上传导出命令文件失败: {e}")))?;

        // 执行导出：windchill wt.load.LoadFromFile -d <export_cmd.xml>
        let export_cmd = format!(
            "\"{}\" wt.load.LoadFromFile -d {remote_export_cmd_xml} -Unattended -NoServerStop -u {admin} -p {admin_password}",
            remote::windchill_bin(&p.os, &p.wt_home, None),
        );
        let export_res = channel.exec(
            &remote::wrap_in_wt_home(&p.os, &p.wt_home, &export_cmd),
            Some(120),
        );
        // 清理导出命令文件
        channel.exec(
            &remote::delete_file_cmd(&p.os, &remote_export_cmd_xml),
            None,
        );

        if export_res.exit_code != 0 {
            let payload = json!({
                "profile": p.name,
                "ok": false,
                "action": format!("type attr-add {attr_name} → {type_name}"),
                "error": format!("导出类型定义失败 (exit {})", export_res.exit_code),
                "stdout": tail_str(export_res.stdout.trim(), 2000),
                "stderr": tail_str(export_res.stderr.trim(), 500),
            });
            return Ok((payload, false));
        }

        // 用 exec 读取导出文件内容（Windchill 会把大类型定义分割成 _0,_1,_2,_3）
        let lists = channel.exec(
            &format!("dir /b \"{}\\temp\\wc-export-{uid}_*.xml\"", p.wt_home),
            Some(30),
        );
        let mut parts: Vec<String> = lists
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        parts.sort();
        if parts.is_empty() {
            let payload = json!({
                "profile": p.name,
                "ok": false,
                "action": format!("type attr-add {attr_name} → {type_name}"),
                "error": format!("导出文件不存在: wc-export-{uid}_*.xml"),
                "export_stdout": tail_str(export_res.stdout.trim(), 2000),
            });
            return Ok((payload, false));
        }

        let mut exported_parts: Vec<String> = Vec::new();
        for (i, part_name) in parts.iter().enumerate() {
            let part_path = remote::join(&p.os, &[&p.wt_home, "temp", part_name]);
            let read_cmd = remote::read_file(&p.os, &part_path);
            let read_res = channel.exec(&read_cmd, Some(30));
            if read_res.exit_code == 0 {
                let mut content = read_res.stdout;
                if i > 0 {
                    // 去掉 <?xml?> ... <NmLoader> 开头的所有内容
                    content = strip_nmloader_header(&content);
                }
                if i < parts.len() - 1 {
                    // 去掉末尾的 </NmLoader>（只有最后一个文件保留）
                    content = strip_nmloader_footer(&content);
                }
                if !content.trim().is_empty() {
                    exported_parts.push(content.trim().to_string());
                }
            }
            channel.exec(&remote::delete_file_cmd(&p.os, &part_path), None);
        }
        let exported_content = exported_parts.join("\n");
        let type_def_xml = match xml::insert_attr_into_exported_xml(
            &exported_content,
            attr_name,
            data_type,
            display_name,
            iba,
        ) {
            Ok(x) => x,
            Err(e) => {
                let payload = json!({
                    "profile": p.name,
                    "ok": false,
                    "action": format!("type attr-add {attr_name} → {type_name}"),
                    "error": e,
                });
                return Ok((payload, false));
            }
        };

        // 写入修改后的类型定义 XML
        let local_attr = write_temp_xml("wc-attr-def-", &type_def_xml)?;
        local_files.push(PathBufCleanup(local_attr.path().to_path_buf()));

        // IBA 软属性：生成 IBA 定义文件
        let local_iba: Option<tempfile::NamedTempFile> = if iba {
            let iba_def_xml = xml::build_iba_def(attr_name, data_type, display_name);
            let f = write_temp_xml("wc-iba-def-", &iba_def_xml)?;
            local_files.push(PathBufCleanup(f.path().to_path_buf()));
            Some(f)
        } else {
            None
        };

        let manifest_xml = if iba {
            xml::build_manifest(&[
                (&iba_def_rel, &format!("IBA definition: {attr_name}")),
                (
                    &type_def_rel,
                    &format!("attr-add {attr_name} -> {type_name}"),
                ),
            ])
        } else {
            xml::build_manifest(&[(
                &type_def_rel,
                &format!("attr-add {attr_name} -> {type_name}"),
            )])
        };
        let local_manifest = write_temp_xml("wc-attr-manifest-", &manifest_xml)?;
        local_files.push(PathBufCleanup(local_manifest.path().to_path_buf()));

        // 上传文件
        if let Some(iba_file) = &local_iba {
            let mut parts = vec![p.wt_home.as_str(), "loadFiles"];
            parts.extend(iba_def_rel.split('/'));
            let remote_iba = remote::join(&p.os, &parts);
            channel
                .upload(&iba_file.path().to_string_lossy(), &remote_iba)
                .map_err(|e| WcError::msg(format!("上传 IBA 定义文件失败: {e}")))?;
        }
        let mut parts = vec![p.wt_home.as_str(), "loadFiles"];
        parts.extend(type_def_rel.split('/'));
        let remote_attr = remote::join(&p.os, &parts);
        channel
            .upload(&local_attr.path().to_string_lossy(), &remote_attr)
            .map_err(|e| WcError::msg(format!("上传类型定义文件失败: {e}")))?;

        let remote_manifest = remote::join(
            &p.os,
            &[
                &p.wt_home,
                "loadFiles",
                "ext",
                "wccli",
                &format!("wc-manifest-{uid}.xml"),
            ],
        );
        channel
            .upload(&local_manifest.path().to_string_lossy(), &remote_manifest)
            .map_err(|e| WcError::msg(format!("上传清单文件失败: {e}")))?;

        // 执行 LoadFileSet 导入
        let cmd = format!(
            "\"{}\" wt.load.LoadFileSet -file {remote_manifest} -Unattended -NoServerStop -u {admin} -p {admin_password}",
            remote::windchill_bin(&p.os, &p.wt_home, None),
        );
        let res = channel.exec(&remote::wrap_in_wt_home(&p.os, &p.wt_home, &cmd), Some(600));

        // 清理远程文件
        channel.exec(&remote::delete_file_cmd(&p.os, &remote_attr), None);
        channel.exec(&remote::delete_file_cmd(&p.os, &remote_manifest), None);
        if local_iba.is_some() {
            let mut parts = vec![p.wt_home.as_str(), "loadFiles"];
            parts.extend(iba_def_rel.split('/'));
            let remote_iba = remote::join(&p.os, &parts);
            channel.exec(&remote::delete_file_cmd(&p.os, &remote_iba), None);
        }

        let ok = res.exit_code == 0;
        let (iba_dn, type_dn) = xml::split_display_names(attr_name, display_name);
        let mut payload = Map::new();
        payload.insert("profile".into(), json!(p.name));
        payload.insert("ok".into(), json!(ok));
        payload.insert(
            "action".into(),
            json!(format!("type attr-add {attr_name} → {type_name}")),
        );
        payload.insert("type".into(), json!(type_name));
        payload.insert("attribute".into(), json!(attr_name));
        payload.insert("dataType".into(), json!(data_type));
        payload.insert("displayName".into(), json!(type_dn));
        payload.insert("iba".into(), json!(iba));
        payload.insert("admin".into(), json!(admin));
        payload.insert("exitCode".into(), json!(res.exit_code));
        payload.insert("stdout".into(), json!(tail_str(res.stdout.trim(), 2000)));
        payload.insert("stderr".into(), json!(tail_str(res.stderr.trim(), 500)));
        payload.insert(
            "hint".into(),
            json!(if ok {
                "属性添加成功。"
            } else {
                "导入失败，检查 stderr。"
            }),
        );
        if iba {
            payload.insert("ibaDisplayName".into(), json!(iba_dn));
        }
        Ok((Value::Object(payload), ok))
    })();
    channel.close();
    // 清理本地临时文件（TempPath drop 时删除）
    for f in &local_files {
        let _ = std::fs::remove_file(&f.0);
    }
    result
}

/// `wc type attr-add-api` 核心：通过 Java API 增量添加属性（不走 LoadFileSet）。
#[allow(clippy::too_many_arguments)]
pub fn attr_add_api_payload(
    type_name: &str,
    attr_name: &str,
    data_type: &str,
    display_name: &str,
    iba: bool,
    multi_value: bool,
    admin_user_override: Option<&str>,
    admin_password: Option<&str>,
    yes: bool,
    force: bool,
    profile: Option<&str>,
) -> WcResult<(Value, bool)> {
    let p = session::resolve_profile(profile)?;
    let admin = resolve_admin(&p, admin_user_override)?;
    let admin_password = credentials::require_as_password(&admin, admin_password)?;
    guard::require_write_confirm(
        &format!("type attr-add-api {attr_name} → {type_name} (管理员 {admin})"),
        p.protected,
        &p.name,
        yes,
        force,
    )?;
    let channel = session::open_channel(&p)?;
    let r = helper::invoke(
        channel.as_ref(),
        &p.os,
        &p.wt_home,
        &[
            "type-attr-add",
            type_name,
            attr_name,
            data_type,
            display_name,
            if iba { "true" } else { "false" },
            if multi_value { "true" } else { "false" },
        ],
        &p,
        false,
        helper::INVOKE_TIMEOUT,
        Some(&admin),
        Some(&admin_password),
    );
    channel.close();
    let r = r.map_err(helper_error)?;

    if r["ok"].as_bool() == Some(true) {
        let (iba_dn, type_dn) = xml::split_display_names(attr_name, display_name);
        let mut data = serde_json::Map::new();
        data.insert("profile".into(), json!(p.name));
        data.insert("ok".into(), json!(true));
        data.insert(
            "action".into(),
            json!(format!("type attr-add-api {attr_name} → {type_name}")),
        );
        data.insert("type".into(), json!(type_name));
        data.insert("attribute".into(), json!(attr_name));
        data.insert("dataType".into(), json!(data_type));
        data.insert("iba".into(), json!(iba));
        data.insert("multiValue".into(), json!(multi_value));
        data.insert("method".into(), json!("api"));
        data.insert("helper".into(), r["deploy"]["status"].clone());
        if let Value::Object(rest) = &r["payload"] {
            data.extend(rest.clone());
        }
        data.insert("displayName".into(), json!(type_dn));
        if iba {
            data.insert("ibaDisplayName".into(), json!(iba_dn));
        }
        Ok((Value::Object(data), true))
    } else {
        let payload = &r["payload"];
        let error = if payload.is_object() {
            payload
                .get("error")
                .cloned()
                .unwrap_or(json!(payload.to_string()))
        } else {
            payload.clone()
        };
        let trace = if payload.is_object() {
            payload.get("trace").cloned().unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        Ok((
            json!({
                "profile": p.name,
                "ok": false,
                "action": format!("type attr-add-api {attr_name} → {type_name}"),
                "error": error,
                "trace": trace,
            }),
            false,
        ))
    }
}

/// 本地临时文件句柄：drop 或显式清理时删除。
struct PathBufCleanup(std::path::PathBuf);

impl Drop for PathBufCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write_temp_xml(prefix: &str, content: &str) -> WcResult<tempfile::NamedTempFile> {
    let f = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(".xml")
        .tempfile()
        .map_err(|e| WcError::msg(format!("创建临时文件失败: {e}")))?;
    std::fs::write(f.path(), content).map_err(|e| WcError::msg(format!("写临时文件失败: {e}")))?;
    Ok(f)
}

fn tail_str(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        chars[chars.len() - n..].iter().collect()
    }
}

/// 去掉 `<?xml?> ... <NmLoader ...>` 开头（含标签本身与其后空白）。
fn strip_nmloader_header(content: &str) -> String {
    static RE: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
        fancy_regex::Regex::new(r"(?s)^.*?<NmLoader[^>]*>\s*").expect("nmloader header")
    });
    RE.replace(content, "").into_owned()
}

/// 去掉末尾的 `</NmLoader>`。
fn strip_nmloader_footer(content: &str) -> String {
    static RE: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
        fancy_regex::Regex::new(r"(?s)\s*</NmLoader>\s*$").expect("nmloader footer")
    });
    RE.replace(content, "").into_owned()
}

/// `wc type` 子命令。
#[derive(Subcommand, Debug)]
pub enum TypeCmd {
    /// 列出 Windchill 建模对象（只读，含 className 和 tableName）
    List {
        /// 最大返回数（默认 100，上限 1000）
        #[arg(short = 'n', long, default_value_t = 100)]
        limit: i64,
        /// 通过 RMS 认证为指定用户（须同时 --password）
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 查看模型完整详情（只读）
    Show {
        /// 模型全限定类名，如 wt.part.WTPart
        class_name: String,
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 查询模型对应的数据库表数据（只读）
    Data {
        /// 模型全限定类名
        class_name: String,
        /// SQL WHERE 条件（不含 WHERE 关键字），如 "name like '%规范%'"
        #[arg(short = 'w', long)]
        where_clause: Option<String>,
        /// 最大返回行数（默认 50，上限 500）
        #[arg(short = 'n', long, default_value_t = 50)]
        limit: i64,
        #[arg(long = "as", visible_alias = "as-user")]
        as_user: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 通过 LoadFileSet 导入给已有类型增量添加一个属性
    AttrAdd {
        /// 目标类型内部名
        type_name: String,
        /// 新属性逻辑名
        attr_name: String,
        /// 属性类型：string / boolean / integer / double / long / timestamp
        #[arg(short = 't', long)]
        data_type: String,
        /// 显示名。类型属性只用中文名；IBA 全局可重用属性自动加 (逻辑名)
        #[arg(short = 'd', long)]
        display_name: String,
        /// IBA 软属性（默认）或硬属性
        #[arg(long = "iba", default_value_t = true, overrides_with = "hard")]
        iba: bool,
        #[arg(long = "hard", overrides_with = "iba")]
        hard: bool,
        /// 站点管理员（默认取 profile.admin_user）
        #[arg(long)]
        admin_user: Option<String>,
        /// 管理员密码明文（向用户索要后传入）
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
    /// 通过 Java API 给已有类型增量添加属性（不走 LoadFileSet）
    AttrAddApi {
        type_name: String,
        attr_name: String,
        #[arg(short = 't', long)]
        data_type: String,
        #[arg(short = 'd', long)]
        display_name: String,
        #[arg(long = "iba", default_value_t = true, overrides_with = "hard")]
        iba: bool,
        #[arg(long = "hard", overrides_with = "iba")]
        hard: bool,
        /// 多值属性（默认单值）
        #[arg(
            long = "multi-value",
            default_value_t = false,
            overrides_with = "single_value"
        )]
        multi_value: bool,
        #[arg(long = "single-value", overrides_with = "multi_value")]
        single_value: bool,
        #[arg(long)]
        admin_user: Option<String>,
        /// 管理员密码明文（向用户索要后传入）
        #[arg(long)]
        password: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(short = 'p', long)]
        profile: Option<String>,
        #[arg(long)]
        pretty: bool,
    },
}

impl TypeCmd {
    pub fn run(&self) -> WcResult<crate::cli::Outcome> {
        let emit_pair = |payload: Value, ok: bool, pretty: bool| -> WcResult<crate::cli::Outcome> {
            if ok {
                Ok(crate::cli::Outcome::Emit(payload, pretty))
            } else {
                output::emit(&payload, pretty);
                Err(WcError::exit(1))
            }
        };
        match self {
            TypeCmd::List {
                limit,
                as_user,
                password,
                profile,
                pretty,
            } => {
                let (payload, ok) = list_payload(
                    *limit,
                    as_user.as_deref(),
                    password.as_deref(),
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
            TypeCmd::Show {
                class_name,
                as_user,
                password,
                profile,
                pretty,
            } => {
                let (payload, ok) = show_payload(
                    class_name,
                    as_user.as_deref(),
                    password.as_deref(),
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
            TypeCmd::Data {
                class_name,
                where_clause,
                limit,
                as_user,
                password,
                profile,
                pretty,
            } => {
                let (payload, ok) = data_payload(
                    class_name,
                    where_clause.as_deref(),
                    *limit,
                    as_user.as_deref(),
                    password.as_deref(),
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
            TypeCmd::AttrAdd {
                type_name,
                attr_name,
                data_type,
                display_name,
                iba,
                hard,
                admin_user,
                password,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = attr_add_payload(
                    type_name,
                    attr_name,
                    data_type,
                    display_name,
                    *iba && !*hard,
                    admin_user.as_deref(),
                    password.as_deref(),
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
            TypeCmd::AttrAddApi {
                type_name,
                attr_name,
                data_type,
                display_name,
                iba,
                hard,
                multi_value,
                single_value,
                admin_user,
                password,
                yes,
                force,
                profile,
                pretty,
            } => {
                let (payload, ok) = attr_add_api_payload(
                    type_name,
                    attr_name,
                    data_type,
                    display_name,
                    *iba && !*hard,
                    *multi_value && !*single_value,
                    admin_user.as_deref(),
                    password.as_deref(),
                    *yes,
                    *force,
                    profile.as_deref(),
                )?;
                emit_pair(payload, ok, *pretty)
            }
        }
    }
}
