//! wc rest：REST 通道测试（URL 拼接 / 认证 / 请求组装 / ping，移植 test_rest.py）。

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use windchill_cli::config::Profile;
use windchill_cli::rest::{
    self, DEFAULT_TIMEOUT, HttpResponse, HttpTransport, RestError, RestTarget,
};

const TOKEN_URL: &str = "http://h:8080/Windchill/oauth2/token";

type RouteFn = Arc<
    dyn Fn(&str, &str, &[(String, String)], Option<&[u8]>) -> Result<HttpResponse, RestError>
        + Send
        + Sync,
>;

fn profile(rest_cfg: Value) -> Profile {
    Profile {
        name: "dev".into(),
        host: "h".into(),
        user: "u".into(),
        os: "linux".into(),
        wt_home: "/opt/ptc/Windchill_12.0".into(),
        rest: rest_cfg,
        ..Default::default()
    }
}

fn empty_profile() -> Profile {
    profile(json!({}))
}

/// 按 (METHOD, url) 路由的假传输层。
#[derive(Default)]
struct FakeTransport {
    routes: std::sync::Mutex<BTreeMap<(String, String), RouteFn>>,
    calls: std::sync::Mutex<Vec<Value>>,
}

impl FakeTransport {
    fn route(
        &self,
        method: &str,
        url: &str,
        f: impl Fn(&str, &str, &[(String, String)], Option<&[u8]>) -> Result<HttpResponse, RestError>
        + Send
        + Sync
        + 'static,
    ) {
        self.routes
            .lock()
            .unwrap()
            .insert((method.to_uppercase(), url.to_string()), Arc::new(f));
    }

    fn urls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|c| c["url"].as_str().unwrap().to_string())
            .collect()
    }

    fn call(&self, idx: usize) -> Value {
        self.calls.lock().unwrap()[idx].clone()
    }

    fn header(&self, idx: usize, name: &str) -> Option<String> {
        let call = self.call(idx);
        call["headers"].as_object().and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str().unwrap_or_default().to_string())
        })
    }
}

fn json_response(status: u16, payload: Value) -> HttpResponse {
    HttpResponse {
        status,
        reason: "OK".into(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: serde_json::to_vec(&payload).unwrap(),
    }
}

fn token_ok() -> HttpResponse {
    json_response(
        200,
        json!({"access_token": "tok-abcdef123456", "token_type": "bearer", "expires_in": 3600}),
    )
}

impl HttpTransport for FakeTransport {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        timeout: u64,
        verify_ssl: bool,
        use_proxy: bool,
    ) -> Result<HttpResponse, RestError> {
        self.calls.lock().unwrap().push(json!({
            "method": method, "url": url,
            "headers": headers.iter().cloned().collect::<BTreeMap<_,_>>(),
            "body": body.map(|b| String::from_utf8_lossy(b).into_owned()),
            "timeout": timeout, "verify_ssl": verify_ssl, "use_proxy": use_proxy,
        }));
        let key = (method.to_uppercase(), url.to_string());
        let handler = self.routes.lock().unwrap().get(&key).cloned();
        match handler {
            Some(f) => f(method, url, headers, body),
            None => Ok(HttpResponse {
                status: 404,
                reason: "Not Found".into(),
                headers: vec![],
                body: b"{\"error\":\"no route\"}".to_vec(),
            }),
        }
    }
}

// ---------------------------------------------------------------- 配置解析

#[test]
fn default_base_url_from_host() {
    let t = rest::resolve_target(&empty_profile()).unwrap();
    assert_eq!(t.base_url, "http://h:8080/Windchill");
    assert_eq!(t.auth, "none");
    assert_eq!(t.timeout, DEFAULT_TIMEOUT);
}

#[test]
fn explicit_target_config() {
    let t = rest::resolve_target(&profile(json!({
        "base_url": "https://wc.example.com/Windchill", "auth": "oauth2",
        "user": "wcadmin", "client_id": "cid", "scope": "wc.rest",
        "verify_ssl": true, "timeout": 90,
    })))
    .unwrap();
    assert_eq!(t.base_url, "https://wc.example.com/Windchill");
    assert_eq!(t.auth, "oauth2");
    assert_eq!(t.client_id, "cid");
    assert!(t.verify_ssl);
    assert_eq!(t.timeout, 90);
}

#[test]
fn base_url_gets_scheme_when_missing() {
    let t = rest::resolve_target(&profile(
        json!({"base_url": "wc.example.com:8080", "password": "pw"}),
    ))
    .unwrap();
    assert_eq!(t.base_url, "http://wc.example.com:8080");
}

#[test]
fn base_url_without_port_uses_http_default() {
    // 很多部署在 IIS/Apache 后面监听 80；不写端口应能落到 80
    let t = rest::resolve_target(&profile(
        json!({"base_url": "pdm.example.com/Windchill", "password": "pw"}),
    ))
    .unwrap();
    assert_eq!(t.base_url, "http://pdm.example.com/Windchill");
    assert_eq!(
        rest::join_url(&t.base_url, "/app/"),
        "http://pdm.example.com/Windchill/app/"
    );
}

#[test]
fn trailing_slash_stripped() {
    assert_eq!(
        rest::resolve_target(&profile(
            json!({"base_url": "http://h:8080/Windchill/", "password": "pw"})
        ))
        .unwrap()
        .base_url,
        "http://h:8080/Windchill"
    );
}

#[test]
fn invalid_auth_rejected() {
    let err =
        rest::resolve_target(&profile(json!({"auth": "kerberos", "password": "pw"}))).unwrap_err();
    assert!(err.0.contains("rest.auth"));
}

#[test]
fn invalid_timeout_rejected() {
    let err =
        rest::resolve_target(&profile(json!({"timeout": "soon", "password": "pw"}))).unwrap_err();
    assert!(err.0.contains("timeout"));
}

#[test]
fn target_to_json_has_no_secret() {
    let t = rest::resolve_target(&profile(json!({
        "auth": "oauth2", "client_id": "cid", "client_secret": "s3cr3t",
    })))
    .unwrap();
    assert!(
        !serde_json::to_string(&t.to_json())
            .unwrap()
            .contains("s3cr3t")
    );
}

#[test]
fn config_example_rest_section_is_valid() {
    // config.example.yaml 的 rest 段必须能被真实解析（防文档漂移）
    let text = std::fs::read_to_string("config.example.yaml").unwrap();
    let data: Value = serde_yaml::from_str(&text).unwrap();
    let prof = Profile::from_value("dev", &data["profiles"]["dev"]);
    let target = rest::resolve_target(&prof).unwrap();
    assert!(matches!(target.auth.as_str(), "none" | "basic" | "oauth2"));
    assert!(target.base_url.starts_with("http"));
}

#[test]
fn profile_rest_roundtrips_through_config() {
    let _env = common::cli_env();
    let p = profile(
        json!({"auth": "oauth2", "user": "wcadmin", "client_id": "cid", "scope": "wc.rest", "password": "pw"}),
    );
    windchill_cli::config::upsert_profile(&p, true).unwrap();
    let again = windchill_cli::config::get_profile(Some("dev")).unwrap();
    assert_eq!(again.rest, p.rest);
    assert_eq!(rest::resolve_target(&again).unwrap().client_id, "cid");
}

// ---------------------------------------------------------------- URL 拼接

#[test]
fn join_url_variants() {
    let base = "http://h:8080/Windchill";
    assert_eq!(
        rest::join_url(base, "/wm/parts"),
        "http://h:8080/Windchill/wm/parts"
    );
    assert_eq!(
        rest::join_url(base, "wm/parts"),
        "http://h:8080/Windchill/wm/parts"
    );
    assert_eq!(
        rest::join_url(base, "Windchill/wm/parts"),
        "http://h:8080/Windchill/wm/parts"
    );
    assert_eq!(
        rest::join_url(base, "/Windchill/wm/parts"),
        "http://h:8080/Windchill/wm/parts"
    );
    assert_eq!(rest::join_url(base, ""), "http://h:8080/Windchill/");
    assert_eq!(rest::join_url(base, "/"), "http://h:8080/Windchill/");
    assert_eq!(
        rest::join_url(base, "http://other.example/x"),
        "http://other.example/x"
    );
}

#[test]
fn join_url_without_context_path() {
    assert_eq!(
        rest::join_url("http://h:9000", "/api/x"),
        "http://h:9000/api/x"
    );
}

// ---------------------------------------------------------------- 请求组装

#[test]
fn build_query_encodes_and_flattens() {
    let q = rest::build_query(&[
        ("a".into(), json!("1 2")),
        ("b".into(), json!(true)),
        ("c".into(), Value::Null),
        ("d".into(), json!(["x", "y"])),
    ]);
    assert!(q.contains("a=1+2") && q.contains("b=true") && q.contains("d=x&d=y"));
    assert!(!q.contains("c="));
}

#[test]
fn build_query_empty() {
    assert_eq!(rest::build_query(&[]), "");
}

#[test]
fn basic_auth_header_value() {
    assert_eq!(rest::basic_auth_header("u", "p"), "Basic dTpw");
}

fn make_target(auth: &str, user: &str, client_id: &str) -> RestTarget {
    RestTarget {
        base_url: "http://h:8080/Windchill".into(),
        auth: auth.into(),
        user: user.into(),
        client_id: client_id.into(),
        ..Default::default()
    }
}

#[test]
fn token_request_body_has_password_grant() {
    let t = make_target("oauth2", "wcadmin", "cid");
    let body = String::from_utf8(rest::token_request_body(&t, "pw")).unwrap();
    assert!(body.contains("grant_type=password"));
    assert!(body.contains("client_id=cid"));
    assert!(body.contains("username=wcadmin"));
    assert!(body.contains("password=pw"));
    // client_secret 缺省时回退到同一密码位
    assert!(body.contains("client_secret=pw"));
}

#[test]
fn token_request_body_explicit_secret_and_scope() {
    let t = RestTarget {
        base_url: "http://h".into(),
        auth: "oauth2".into(),
        user: "u".into(),
        client_id: "cid".into(),
        client_secret: "sec".into(),
        scope: "wc.rest".into(),
        ..Default::default()
    };
    let body = String::from_utf8(rest::token_request_body(&t, "pw")).unwrap();
    assert!(body.contains("client_secret=sec") && body.contains("scope=wc.rest"));
}

#[test]
fn parse_token_body_json_and_form() {
    assert_eq!(
        rest::parse_token_body(b"{\"access_token\":\"t\"}").unwrap()["access_token"],
        "t"
    );
    let form = rest::parse_token_body(b"access_token=t&scope=s").unwrap();
    assert_eq!(form["access_token"], "t");
    assert_eq!(form["scope"], "s");
}

#[test]
fn parse_token_body_empty_raises() {
    let err = rest::parse_token_body(b"  ").unwrap_err();
    assert!(err.0.contains("空响应"));
}

fn resp_of(status: u16, content_type: &str, body: &[u8]) -> HttpResponse {
    HttpResponse {
        status,
        reason: String::new(),
        headers: if content_type.is_empty() {
            vec![]
        } else {
            vec![("Content-Type".into(), content_type.into())]
        },
        body: body.to_vec(),
    }
}

#[test]
fn decode_body_kinds() {
    let (parsed, kind, _) =
        rest::decode_body(&resp_of(200, "application/json", b"{\"a\":1}"), 200_000);
    assert_eq!(kind, "json");
    assert_eq!(parsed["a"], 1);

    let (parsed, kind, _) = rest::decode_body(&resp_of(200, "text/plain", b"hello"), 200_000);
    assert_eq!(kind, "text");
    assert_eq!(parsed, json!("hello"));

    let (parsed, kind, _) = rest::decode_body(&resp_of(204, "", b""), 200_000);
    assert_eq!(kind, "empty");
    assert!(parsed.is_null());
}

#[test]
fn decode_body_sniffs_json_without_content_type() {
    let (parsed, kind, _) = rest::decode_body(&resp_of(200, "", b"[1,2]"), 200_000);
    assert_eq!(kind, "json");
    assert_eq!(parsed, json!([1, 2]));
}

#[test]
fn decode_body_truncates_long_text() {
    let (parsed, kind, truncated) = rest::decode_body(&resp_of(200, "", &vec![b'x'; 5000]), 100);
    assert_eq!(kind, "text");
    assert_eq!(parsed.as_str().unwrap().chars().count(), 100);
    assert!(truncated);
}

#[test]
fn token_preview_masks() {
    assert_eq!(rest::token_preview("short"), "***");
    assert!(rest::token_preview(&"a".repeat(40)).starts_with("aaaaaa"));
}

// ---------------------------------------------------------------- token 获取

#[test]
fn obtain_token_success() {
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| Ok(token_ok()));
    let target = make_target("oauth2", "u", "cid");
    let (token, raw) = rest::obtain_token(&t, &target, "pw").unwrap();
    assert_eq!(token, "tok-abcdef123456");
    assert_eq!(raw["expires_in"], "3600");
    assert_eq!(t.call(0)["url"], TOKEN_URL);
    assert!(t.call(0)["body"].is_string());
}

#[test]
fn obtain_token_requires_client_id() {
    let target = RestTarget {
        base_url: "http://h".into(),
        auth: "oauth2".into(),
        user: "u".into(),
        ..Default::default()
    };
    let t = FakeTransport::default();
    let err = rest::obtain_token(&t, &target, "pw").unwrap_err();
    assert!(err.0.contains("client_id"));
}

#[test]
fn obtain_token_http_error_surfaces_description() {
    let err_resp = json_response(
        401,
        json!({"error":"invalid_client","error_description":"bad client"}),
    );
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, move |_, _, _, _| {
        let resp = err_resp.clone();
        Ok(resp)
    });
    let target = make_target("oauth2", "u", "cid");
    let err = rest::obtain_token(&t, &target, "pw").unwrap_err();
    assert!(err.0.contains("bad client"));
}

#[test]
fn obtain_token_missing_access_token() {
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| {
        Ok(json_response(200, json!({"scope": "s"})))
    });
    let target = make_target("oauth2", "u", "cid");
    let err = rest::obtain_token(&t, &target, "pw").unwrap_err();
    assert!(err.0.contains("access_token"));
}

#[test]
fn fetch_token_returns_preview_only() {
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| {
        Ok(json_response(
            200,
            json!({"access_token": "supersecrettoken", "token_type": "bearer"}),
        ))
    });
    let target = make_target("oauth2", "u", "cid");
    let summary = rest::fetch_token(&t, &target, "pw").unwrap();
    assert_eq!(summary["token_preview"], "supers...oken");
    assert!(
        !serde_json::to_string(&summary)
            .unwrap()
            .contains("supersecrettoken")
    );
}

// ---------------------------------------------------------------- request

fn basic_profile() -> Profile {
    profile(json!({"auth": "basic", "user": "wcadmin", "password": "pw"}))
}

fn user_profile() -> Profile {
    profile(json!({"auth": "basic", "user": "u", "password": "pw"}))
}

#[test]
fn request_basic_sends_authorization() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/wm/parts", |_, _, _, _| {
        Ok(json_response(200, json!({"ok": 1})))
    });
    let p = basic_profile();
    let out = rest::request(
        &t,
        &p,
        "GET",
        "/wm/parts",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(out["ok"], true);
    assert_eq!(out["body"]["ok"], 1);
    assert_eq!(out["auth"], "basic");
    assert_eq!(
        t.header(0, "Authorization").as_deref(),
        Some("Basic d2NhZG1pbjpwdw==")
    );
}

#[test]
fn request_oauth2_fetches_token_once_then_bearer() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| Ok(token_ok()));
    t.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(json_response(200, json!({"a": 1})))
    });
    let p =
        profile(json!({"auth": "oauth2", "user": "wcadmin", "client_id": "cid", "password": "pw"}));
    let out = rest::request(
        &t,
        &p,
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(out["body"]["a"], 1);
    assert_eq!(out["token"]["token_preview"], "tok-ab...3456");
    assert_eq!(
        t.urls(),
        vec![
            TOKEN_URL.to_string(),
            "http://h:8080/Windchill/x".to_string()
        ]
    );
    assert_eq!(
        t.header(1, "Authorization").as_deref(),
        Some("Bearer tok-abcdef123456")
    );
}

#[test]
fn request_appends_query() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/s?q=a+b", |_, _, _, _| {
        Ok(json_response(200, json!([])))
    });
    let p = user_profile();
    let mut query = BTreeMap::new();
    query.insert("q".to_string(), json!("a b"));
    let out = rest::request(
        &t,
        &p,
        "GET",
        "/s",
        &query,
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert!(out["url"].as_str().unwrap().ends_with("?q=a+b"));
}

#[test]
fn request_form_body_content_type() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", "http://h:8080/Windchill/p", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    let p = user_profile();
    let mut form = BTreeMap::new();
    form.insert("a".to_string(), "1".to_string());
    rest::request(
        &t,
        &p,
        "POST",
        "/p",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        Some(&form),
        None,
        None,
    )
    .unwrap();
    assert_eq!(t.call(0)["body"].as_str(), Some("a=1"));
    assert_eq!(
        t.header(0, "Content-Type").as_deref(),
        Some("application/x-www-form-urlencoded")
    );
}

#[test]
fn request_json_body_default_content_type() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", "http://h:8080/Windchill/p", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    let p = user_profile();
    rest::request(
        &t,
        &p,
        "POST",
        "/p",
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some(b"{\"k\":1}".to_vec()),
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(t.call(0)["body"].as_str(), Some("{\"k\":1}"));
    assert_eq!(
        t.header(0, "Content-Type").as_deref(),
        Some("application/json")
    );
}

#[test]
fn request_extra_headers_override() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    let p = user_profile();
    let mut extra = BTreeMap::new();
    extra.insert("Accept".to_string(), "text/plain".to_string());
    rest::request(
        &t,
        &p,
        "GET",
        "/x",
        &BTreeMap::new(),
        &extra,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(t.header(0, "Accept").as_deref(), Some("text/plain"));
}

#[test]
fn request_non_2xx_returns_result_not_raise() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", "http://h:8080/Windchill/p", |_, _, _, _| {
        Ok(HttpResponse {
            status: 409,
            reason: "Conflict".into(),
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: b"{\"error\":\"dup\"}".to_vec(),
        })
    });
    let p = user_profile();
    let out = rest::request(
        &t,
        &p,
        "POST",
        "/p",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(out["ok"], false);
    assert_eq!(out["status"], 409);
    assert_eq!(out["body"]["error"], "dup");
}

#[test]
fn request_surfaces_www_authenticate() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(HttpResponse {
            status: 401,
            reason: "Unauthorized".into(),
            headers: vec![("WWW-Authenticate".into(), "Bearer".into())],
            body: vec![],
        })
    });
    let p = user_profile();
    let out = rest::request(
        &t,
        &p,
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(out["response_headers"]["WWW-Authenticate"], "Bearer");
}

#[test]
fn request_basic_without_password_raises() {
    let _env = common::cli_env();
    let p = profile(json!({"auth": "basic", "user": "u"}));
    let t = FakeTransport::default();
    let err = rest::request(
        &t,
        &p,
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap_err();
    assert!(err.0.contains("rest-password") || err.0.contains("REST 密码"));
}

#[test]
fn request_requires_user() {
    let _env = common::cli_env();
    let p = profile(json!({"auth": "basic", "password": "pw"}));
    let t = FakeTransport::default();
    let err = rest::request(
        &t,
        &p,
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap_err();
    assert!(err.0.contains("rest.user"));
}

#[test]
fn request_auth_none_sends_no_authorization() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    let out = rest::request(
        &t,
        &empty_profile(),
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert!(t.header(0, "Authorization").is_none());
    assert_eq!(out["auth"], "none");
}

// ---------------------------------------------------------------- ping

#[test]
fn ping_reachable() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/", |_, _, _, _| {
        Ok(HttpResponse {
            status: 200,
            reason: "OK".into(),
            headers: vec![],
            body: vec![],
        })
    });
    let out = rest::ping(&t, &empty_profile()).unwrap();
    assert_eq!(out["ok"], true);
    assert_eq!(out["reachable"], true);
}

#[test]
fn ping_401_reports_auth_failure() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/", |_, _, _, _| {
        Ok(HttpResponse {
            status: 401,
            reason: "Unauthorized".into(),
            headers: vec![],
            body: vec![],
        })
    });
    let out = rest::ping(
        &t,
        &profile(json!({"auth": "basic", "user": "u", "password": "pw"})),
    )
    .unwrap();
    assert_eq!(out["ok"], false);
    assert_eq!(out["authenticated"], false);
    assert!(out["hint"].as_str().unwrap().contains("认证被拒"));
}

#[test]
fn ping_404_still_reachable() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/", |_, _, _, _| {
        Ok(HttpResponse {
            status: 404,
            reason: "Not Found".into(),
            headers: vec![],
            body: vec![],
        })
    });
    let out = rest::ping(
        &t,
        &profile(json!({"auth": "basic", "user": "u", "password": "pw"})),
    )
    .unwrap();
    assert_eq!(out["reachable"], true);
    assert_eq!(out["authenticated"], true);
    assert!(out["hint"].as_str().unwrap().contains("404"));
}

#[test]
fn ping_missing_password_gives_hint() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    let out = rest::ping(&t, &profile(json!({"auth": "basic", "user": "u"}))).unwrap();
    assert_eq!(out["ok"], false);
    assert_eq!(out["password_source"], "missing");
    assert!(
        out["hint"].as_str().unwrap().contains("rest-password")
            || out["hint"].as_str().unwrap().contains("REST 密码")
    );
}

#[test]
fn ping_network_error_reported() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("GET", "http://h:8080/Windchill/", |_, _, _, _| {
        Err(RestError("连接被拒绝".into()))
    });
    let out = rest::ping(&t, &empty_profile()).unwrap();
    assert_eq!(out["ok"], false);
    assert_eq!(out["reachable"], false);
    assert!(out["error"].as_str().unwrap().contains("连接被拒绝"));
}

#[test]
fn ping_oauth2_validates_token_flow() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| Ok(token_ok()));
    let out = rest::ping(
        &t,
        &profile(json!({"auth": "oauth2", "user": "u", "client_id": "cid", "password": "pw"})),
    )
    .unwrap();
    assert_eq!(out["ok"], true);
    assert_eq!(out["authenticated"], true);
    assert_eq!(out["token"]["token_preview"], "tok-ab...3456");
    // ping 只验证凭据，不必再打业务端点
    assert_eq!(t.urls(), vec![TOKEN_URL.to_string()]);
}

#[test]
fn ping_oauth2_bad_credentials() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    t.route("POST", TOKEN_URL, |_, _, _, _| {
        Ok(json_response(401, json!({"error": "invalid_grant"})))
    });
    let out = rest::ping(
        &t,
        &profile(json!({"auth": "oauth2", "user": "u", "client_id": "cid", "password": "pw"})),
    )
    .unwrap();
    assert_eq!(out["ok"], false);
    assert_eq!(out["authenticated"], false);
    assert!(out["error"].as_str().unwrap().contains("invalid_grant"));
}

#[test]
fn ping_password_source_profile() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    let out = rest::ping(
        &t,
        &profile(json!({"auth": "basic", "user": "u", "password": "from-profile"})),
    )
    .unwrap();
    assert_eq!(out["password_source"], "profile");
}

#[test]
fn password_source_missing_when_neither() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    let out = rest::ping(&t, &profile(json!({"auth": "basic", "user": "u"}))).unwrap();
    assert_eq!(out["password_source"], "missing");
}

#[test]
fn proxy_default_off_and_threaded_to_transport() {
    // 默认不走系统代理——Authorization 头不能经过代理（凭据泄露）
    assert!(!rest::resolve_target(&empty_profile()).unwrap().use_proxy);
    let t = rest::resolve_target(&profile(json!({"use_proxy": true, "password": "pw"}))).unwrap();
    assert!(t.use_proxy);

    let _env = common::cli_env();
    let t1 = FakeTransport::default();
    t1.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    rest::request(
        &t1,
        &profile(json!({"auth": "basic", "user": "u", "use_proxy": true, "password": "pw"})),
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(t1.call(0)["use_proxy"], true);
    let t2 = FakeTransport::default();
    t2.route("GET", "http://h:8080/Windchill/x", |_, _, _, _| {
        Ok(json_response(200, json!({})))
    });
    rest::request(
        &t2,
        &user_profile(),
        "GET",
        "/x",
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(t2.call(0)["use_proxy"], false);
}

#[test]
fn kv_pairs_parsing() {
    let ok = rest::parse_kv_pairs(&["a=1".into(), "b=x=y".into()]).unwrap();
    assert_eq!(ok.get("a").map(String::as_str), Some("1"));
    assert_eq!(ok.get("b").map(String::as_str), Some("x=y"));
    let err = rest::parse_kv_pairs(&["noequal".into()]).unwrap_err();
    assert!(err.0.contains("key=value"));
}

#[test]
fn rejects_foreign_origins_before_authentication() {
    let _env = common::cli_env();
    for auth in ["basic", "oauth2"] {
        let p = profile(json!({"auth": auth, "user": "u", "password": "pw"}));
        for path in [
            "http://other:8080/x",
            "http://h:8081/x",
            "https://h:8080/x",
            "http://u:pw@h:8080/x",
        ] {
            let t = FakeTransport::default();
            let err = rest::request(
                &t,
                &p,
                "GET",
                path,
                &BTreeMap::new(),
                &BTreeMap::new(),
                None,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert!(err.to_string().contains("同源"));
            assert!(t.calls.lock().unwrap().is_empty());
        }
    }
}

#[test]
fn accepts_same_origin_absolute_url_with_default_port() {
    let _env = common::cli_env();
    let t = FakeTransport::default();
    let p = profile(
        json!({"base_url": "https://h/Windchill", "auth": "basic", "user": "u", "password": "pw"}),
    );
    let path = "https://H:443/Windchill/x";
    t.route("GET", path, |_, _, _, _| Ok(json_response(200, json!({}))));
    rest::request(
        &t,
        &p,
        "GET",
        path,
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(t.calls.lock().unwrap().len(), 1);
}
