//! `wc which` / `wc info-report` / `wc datautility`：类路径定位、模型属性报告与
//! DataUtility 名称 → 注册类定位。

use serde_json::{Map, Value, json};

use crate::cli::common::MAX_READ_FILE_BYTES;
use crate::error::{WcError, WcResult};
use crate::remote;
use crate::session;

/// `wc which` 核心：查找 Windchill 加载某 class 的来源（wt.util.jmx.Which）。
pub fn which_payload(resource: &str, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let normalized = remote::normalize_which_resource(resource);
    let cmd = remote::wrap_in_wt_home(
        &p.os,
        &p.wt_home,
        &remote::which_cmd(&p.os, &p.wt_home, &normalized, None),
    );
    let channel = session::open_channel(&p)?;
    let res = channel.exec(&cmd, Some(300));
    channel.close();
    let text = res.stdout.trim().to_string();
    let err = res.stderr.trim().to_string();
    if res.exit_code != 0 {
        return Err(WcError::msg(format!(
            "Which 执行失败（exit {}）: {}",
            res.exit_code,
            if err.is_empty() { &text } else { &err }
        ))
        .with_code(res.exit_code)
        .with_extra("resource", normalized.as_str()));
    }
    let locations: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    Ok(json!({
        "profile": p.name,
        "resource": normalized,
        "locations": locations,
        "stdout": if text.is_empty() { None } else { Some(text) },
        "stderr": if err.is_empty() { None } else { Some(err) },
        "command_exit_code": res.exit_code,
    }))
}

/// `wc info-report` 核心：模型属性 ↔ 数据库列映射报告（infoReport）。
pub fn info_report_payload(classname: &str, read: bool, profile: Option<&str>) -> WcResult<Value> {
    let p = session::resolve_profile(profile)?;
    let simple = classname
        .rsplit('.')
        .next()
        .unwrap_or(classname)
        .to_string();
    let temp_dir = remote::join(&p.os, &[&p.wt_home, "temp"]);
    let cmd = remote::wrap_in_wt_home(
        &p.os,
        &p.wt_home,
        &remote::info_report_cmd(&p.os, &p.wt_home, classname, None),
    );
    let channel = session::open_channel(&p)?;
    let result: WcResult<(crate::ssh::ExecResult, Vec<String>)> = (|| {
        let res = channel.exec(&cmd, Some(600));
        if res.exit_code != 0 {
            return Err(WcError::msg(format!(
                "infoReport 执行失败（exit {}）: {}",
                res.exit_code,
                if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                }
            ))
            .with_code(res.exit_code)
            .with_extra("classname", classname));
        }
        let list_res = channel.exec(&remote::list_dir(&p.os, &temp_dir), Some(60));
        let names: Vec<String> = list_res
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect();
        Ok((res, names))
    })();
    let (res, names) = match result {
        Ok(v) => v,
        Err(e) => {
            channel.close();
            return Err(e);
        }
    };
    channel.close();

    let needle = simple.to_lowercase();
    let matched: Vec<String> = names
        .into_iter()
        .filter(|n| n.to_lowercase().contains(&needle))
        .collect();
    let report_paths: Vec<String> = matched
        .iter()
        .map(|n| remote::join(&p.os, &[&temp_dir, n]))
        .collect();

    let mut files_out: Vec<Map<String, Value>> = matched
        .iter()
        .zip(report_paths.iter())
        .map(|(name, path)| {
            let mut m = Map::new();
            m.insert("name".into(), json!(name));
            m.insert("path".into(), json!(path));
            m
        })
        .collect();

    if read && !report_paths.is_empty() {
        for (item, path) in files_out.iter_mut().zip(report_paths.iter()) {
            let sres = session::exec_remote(&p, &remote::file_size_cmd(&p.os, path), Some(30))?;
            let size_str = sres.stdout.trim().to_string();
            match size_str.parse::<i64>() {
                Ok(size) if sres.exit_code == 0 => {
                    item.insert("size".into(), json!(size));
                    if size > MAX_READ_FILE_BYTES {
                        item.insert(
                            "read_error".into(),
                            json!(format!(
                                "超过 1MB（{size}），请用 wc config read-file 或 shell"
                            )),
                        );
                        continue;
                    }
                    let cres = session::exec_remote(&p, &remote::read_file(&p.os, path), Some(60))?;
                    if cres.exit_code != 0 {
                        let msg = cres.stderr.trim().to_string();
                        item.insert(
                            "read_error".into(),
                            json!(if msg.is_empty() {
                                "read failed".to_string()
                            } else {
                                msg
                            }),
                        );
                    } else {
                        item.insert("content".into(), json!(cres.stdout));
                    }
                }
                _ => {
                    item.insert("read_error".into(), json!("无法读取大小"));
                }
            }
        }
    }

    let stdout_trim = res.stdout.trim().to_string();
    let stderr_trim = res.stderr.trim().to_string();
    Ok(json!({
        "profile": p.name,
        "classname": classname,
        "temp_dir": temp_dir,
        "matched_files": files_out,
        "command_exit_code": res.exit_code,
        "stdout": if stdout_trim.is_empty() { None } else { Some(stdout_trim) },
        "stderr": if stderr_trim.is_empty() { None } else { Some(stderr_trim) },
        "hint": format!("完整报告在远端 {temp_dir}；可用 wc config read-file 读取，或加 --read"),
    }))
}

/// DataUtility 在 service.properties 中的服务名（xconf `<Service name>` 的值）。
pub const DATAUTILITY_SERVICE: &str = "com.ptc.core.components.descriptor.DataUtility";

/// `wc datautility --source` 的 xconf 搜索根（相对 WT_HOME；bool = 是否递归）。
/// 只扫这三个有界目录，绝不全量扫 codebase。
const XCONF_SOURCE_ROOTS: [(&str, bool); 3] = [
    ("codebase", false),       // site.xconf / OOTB 顶层 xconf
    ("codebase/config", true), // OOTB 分区 xconf
    ("codebase/ext", true),    // 项目自定义 xconf（常见 conf/ 目录）
];

/// `wc datautility --which` 最多对几个去重后的实现类跑 Which（每次要起 JVM，很慢）。
const WHICH_CLASS_LIMIT: usize = 3;

/// service.properties 里的一条服务注册记录。
///
/// 行形态：`wt.services/svc/<context>/<service>/<selector>/<argTypes>/<index>=<class>[/<instantiation>]`
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceReg {
    pub context: String,
    pub service: String,
    pub selector: String,
    pub arg_types: String,
    pub index: String,
    pub service_class: String,
    pub instantiation: Option<String>,
}

/// 解析一条服务注册行；不符合形态（注释、其它属性）返回 None。
pub fn parse_service_reg_line(line: &str) -> Option<ServiceReg> {
    let line = line.trim();
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    if !key.starts_with("wt.services/svc/") {
        return None;
    }
    let segs: Vec<&str> = key.split('/').collect();
    // wt.services / svc / <context> / <service> / <selector…> / <argTypes> / <index>
    if segs.len() < 7 {
        return None;
    }
    let index = *segs.last()?;
    if index.parse::<u32>().is_err() {
        return None;
    }
    let arg_types = segs[segs.len() - 2];
    let selector = segs[4..segs.len() - 2].join("/");
    if selector.is_empty() {
        return None;
    }
    let value = value.trim();
    let (service_class, instantiation) = match value.rsplit_once('/') {
        Some((c, i)) if !c.is_empty() && !i.is_empty() => (c.to_string(), Some(i.to_string())),
        _ => (value.to_string(), None),
    };
    Some(ServiceReg {
        context: segs[2].to_string(),
        service: segs[3].to_string(),
        selector,
        arg_types: arg_types.to_string(),
        index: index.to_string(),
        service_class,
        instantiation,
    })
}

/// `wc datautility` 查询参数。
#[derive(Debug, Default, Clone)]
pub struct DataUtilityQuery {
    /// DataUtility 名称（selector）或实现类关键字。
    pub name: String,
    /// selector 精确匹配（区分大小写，不再匹配类名）。
    pub exact: bool,
    /// 改查其它服务（缺省 DataUtility）。
    pub service: Option<String>,
    /// 顺带对实现类跑 Which，查加载位置。
    pub which: bool,
    /// 顺带在 codebase xconf 里找候选注册来源文件。
    pub source: bool,
    pub profile: Option<String>,
}

/// `wc datautility` 核心：按名称（selector）在 codebase/service.properties 中
/// 定位 DataUtility 注册类，可选联动 Which（类加载位置）与 xconf 来源搜索。
pub fn datautility_payload(q: &DataUtilityQuery) -> WcResult<Value> {
    let p = session::resolve_profile(q.profile.as_deref())?;
    let qname = q.name.trim();
    let service = q.service.as_deref().unwrap_or(DATAUTILITY_SERVICE).trim();
    if qname.is_empty() || service.is_empty() {
        return Err(WcError::msg("查询名与 --service 均不能为空").with_code(2));
    }
    let svc_props = remote::join(&p.os, &[&p.wt_home, "codebase", "service.properties"]);
    let channel = session::open_channel(&p)?;
    let result: WcResult<Value> = (|| {
        // 1) 单文件 grep service.properties：拿到该服务的全部注册行
        let grep = remote::wrap_in_wt_home(
            &p.os,
            &p.wt_home,
            &remote::grep_file_literal_cmd(&p.os, &svc_props, service),
        );
        let res = channel.exec(&grep, Some(120));
        if res.exit_code > 1 {
            return Err(WcError::msg(format!(
                "读取 service.properties 失败（exit {}）: {}",
                res.exit_code,
                if res.stderr.trim().is_empty() {
                    res.stdout.trim()
                } else {
                    res.stderr.trim()
                }
            ))
            .with_code(res.exit_code)
            .with_extra("path", svc_props.as_str()));
        }
        let needle = qname.to_lowercase();
        let mut matched: Vec<ServiceReg> = Vec::new();
        let mut registered_total = 0usize;
        for line in res.stdout.lines() {
            let Some(reg) = parse_service_reg_line(line) else {
                continue;
            };
            if reg.service != service {
                continue;
            }
            registered_total += 1;
            let hit = if q.exact {
                reg.selector == qname
            } else {
                reg.selector.to_lowercase().contains(&needle)
                    || reg.service_class.to_lowercase().contains(&needle)
            };
            if hit {
                matched.push(reg);
            }
        }

        // 2) --source：按命中的 selector（无命中时按原始查询词，可揪出未 -p 合并的 xconf）
        //    在有界目录里找候选注册来源文件
        let mut source_files: Vec<String> = Vec::new();
        if q.source {
            let mut tokens: Vec<String> = Vec::new();
            for reg in matched.iter().take(5) {
                if !tokens.contains(&reg.selector) {
                    tokens.push(reg.selector.clone());
                }
            }
            if tokens.is_empty() {
                tokens.push(qname.to_string());
            }
            for token in &tokens {
                for (dir, recursive) in XCONF_SOURCE_ROOTS {
                    let cmd = remote::wrap_in_wt_home(
                        &p.os,
                        &p.wt_home,
                        &remote::grep_xconf_names_cmd(&p.os, dir, token, recursive),
                    );
                    let r = channel.exec(&cmd, Some(120));
                    if r.exit_code != 0 {
                        continue; // 目录不存在 / 无命中
                    }
                    for f in r.stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
                        if !source_files.iter().any(|x| x == f) {
                            source_files.push(f.to_string());
                        }
                    }
                }
            }
        }

        // 3) --which：实现类加载位置（去重后最多前 WHICH_CLASS_LIMIT 个）
        let mut which_out: Vec<Value> = Vec::new();
        if q.which {
            let mut classes: Vec<String> = Vec::new();
            for reg in &matched {
                if !classes.contains(&reg.service_class) {
                    classes.push(reg.service_class.clone());
                }
            }
            for class in classes.iter().take(WHICH_CLASS_LIMIT) {
                let cmd = remote::wrap_in_wt_home(
                    &p.os,
                    &p.wt_home,
                    &remote::which_cmd(&p.os, &p.wt_home, class, None),
                );
                let r = channel.exec(&cmd, Some(300));
                let locations: Vec<String> = r
                    .stdout
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(String::from)
                    .collect();
                which_out.push(json!({
                    "service_class": class,
                    "locations": locations,
                    "exit_code": r.exit_code,
                }));
            }
            if classes.len() > WHICH_CLASS_LIMIT {
                which_out.push(json!({
                    "note": format!(
                        "去重后实现类共 {} 个，仅查前 {WHICH_CLASS_LIMIT} 个；其余可单独 wc which",
                        classes.len()
                    ),
                }));
            }
        }

        let matches_json: Vec<Value> = matched
            .iter()
            .map(|r| {
                json!({
                    "selector": r.selector,
                    "context": r.context,
                    "arg_types": r.arg_types,
                    "index": r.index.parse::<u32>().ok(),
                    "service_class": r.service_class,
                    "instantiation": r.instantiation,
                })
            })
            .collect();
        let count = matches_json.len();

        let mut payload = Map::new();
        payload.insert("profile".into(), json!(p.name));
        payload.insert("service".into(), json!(service));
        payload.insert("query".into(), json!(qname));
        payload.insert(
            "match_mode".into(),
            json!(if q.exact { "exact" } else { "contains" }),
        );
        payload.insert("service_properties".into(), json!(svc_props));
        payload.insert("registered_total".into(), json!(registered_total));
        payload.insert("count".into(), json!(count));
        payload.insert("matches".into(), Value::Array(matches_json));
        if q.source {
            payload.insert("source_files".into(), json!(source_files));
        }
        if q.which {
            payload.insert("which".into(), Value::Array(which_out));
        }
        if count == 0 {
            payload.insert(
                "hint".into(),
                json!(format!(
                    "service.properties 里没有匹配 [{qname}] 的注册；可能是 selector 拼写不一致、xconf 改后未 xconfmanager -p 合并、或该属性根本没挂 DataUtility（走平台默认渲染）。加 --source 可在 codebase xconf 里找未合并的声明"
                )),
            );
        }
        Ok(Value::Object(payload))
    })();
    channel.close();
    result
}
