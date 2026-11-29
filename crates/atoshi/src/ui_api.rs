//! Local authenticated loopback HTTP bridge (`127.0.0.1:0` + 256-bit bearer token)
//! for the Dashboard's **Settings** (Class Filter toggles) and **Ask Twin** (SLM Chat)
//! tabs, plus matching CLI subcommands (`atoshi settings`, `atoshi chat`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

use atoshi_core::insights::{
    ChatTurn, TwinDigest, analyze_question_with_history, is_conversational_meta, route_question,
};
use atoshi_core::store::random_bytes;
use atoshi_core::twin::View;
use atoshi_core::x::XLog;
use atoshi_core::Category;
use serde_json::{Value, json};

use crate::backends::{ActiveDecider, active_backend};
use crate::{cloud_chat, data, key, paths, show, two_factor, view};

#[derive(Debug, Clone)]
pub struct UiEndpoint {
    pub url: String,
    pub token: String,
}

static ENDPOINT: OnceLock<UiEndpoint> = OnceLock::new();

pub fn endpoint() -> Option<&'static UiEndpoint> {
    ENDPOINT.get()
}

pub fn endpoint_json() -> Value {
    match endpoint() {
        Some(ep) => json!({ "url": ep.url, "token": ep.token }),
        None => Value::Null,
    }
}

/// Starts the loopback-only (`127.0.0.1:0`) UI API server once per app process.
pub fn serve() -> Result<&'static UiEndpoint, String> {
    if let Some(ep) = ENDPOINT.get() {
        return Ok(ep);
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("ui api bind: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = hex_encode(&random_bytes::<32>().map_err(|e| e.to_string())?);
    let ep = UiEndpoint {
        url: format!("http://127.0.0.1:{port}"),
        token: token.clone(),
    };
    let _ = ENDPOINT.set(ep);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let expected = token.clone();
            std::thread::spawn(move || {
                let _ = handle_http(stream, &expected);
            });
        }
    });
    Ok(ENDPOINT.get().expect("UI endpoint initialized"))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn handle_http(mut stream: TcpStream, expected_token: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let (method, raw_path, path, headers, body) = read_http_request(&mut stream)?;
    if method == "OPTIONS" {
        return write_http_response(&mut stream, 204, "application/json; charset=utf-8", b"");
    }

    let header_tok = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("x-atoshi-token"))
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();
    let query_tok = raw_path
        .split_once("token=")
        .map(|(_, rest)| rest.split('&').next().unwrap_or_default())
        .unwrap_or_default();
    let provided = if !header_tok.is_empty() { header_tok } else { query_tok };
    if !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
        let err = json!({"error": "unauthorized"}).to_string();
        return write_http_response(&mut stream, 403, "application/json; charset=utf-8", err.as_bytes());
    }

    if method == "GET" && path == "/" {
        return match view::current_page() {
            Ok(html) => write_http_response(&mut stream, 200, "text/html; charset=utf-8", html.as_bytes()),
            Err(err) => write_http_response(&mut stream, 500, "text/plain; charset=utf-8", err.as_bytes()),
        };
    }

    let (status, payload) = dispatch_api(&method, &path, &body);
    let bytes = payload.to_string().into_bytes();
    write_http_response(&mut stream, status, "application/json; charset=utf-8", &bytes)
}

/// `atoshi ui [--port 8787] [--no-open]`: serves the interactive Settings + Ask Twin dashboard on `127.0.0.1`.
pub fn ui_cmd(args: &[String]) -> ExitCode {
    let mut port: u16 = 8787;
    let mut open_browser = true;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                let Some(val) = args.get(i + 1).and_then(|s| s.parse::<u16>().ok()) else {
                    eprintln!("usage: atoshi ui [--port <port>] [--no-open]");
                    return ExitCode::from(2);
                };
                port = val;
                i += 2;
            }
            "--no-open" => {
                open_browser = false;
                i += 1;
            }
            "-h" | "--help" => {
                println!("usage: atoshi ui [--port 8787] [--no-open]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("atoshi ui: unknown argument `{other}`");
                return ExitCode::from(2);
            }
        }
    }

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(err) => {
            eprintln!("atoshi ui: cannot bind 127.0.0.1:{port}: {err}");
            return ExitCode::FAILURE;
        }
    };
    let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let token = match random_bytes::<32>() {
        Ok(b) => hex_encode(&b),
        Err(err) => {
            eprintln!("atoshi ui: {err}");
            return ExitCode::FAILURE;
        }
    };
    let base_url = format!("http://127.0.0.1:{actual_port}");
    let _ = ENDPOINT.set(UiEndpoint { url: base_url.clone(), token: token.clone() });
    let launch_url = format!("{base_url}/?token={token}");
    println!("Atoshi Twin UI running locally at {launch_url}");
    println!("Press Ctrl-C to stop.");
    if open_browser && cfg!(target_os = "macos") {
        let _ = std::process::Command::new("/usr/bin/open").arg(&launch_url).spawn();
    }
    for stream in listener.incoming().flatten() {
        let expected = token.clone();
        std::thread::spawn(move || {
            let _ = handle_http(stream, &expected);
        });
    }
    ExitCode::SUCCESS
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn dispatch_api(method: &str, path: &str, body: &[u8]) -> (u16, Value) {
    match (method, path) {
        ("GET", "/api/state") => match view::current_data_json() {
            Ok(state) => (200, state),
            Err(err) => (500, json!({"error": err})),
        },
        ("POST", "/api/settings") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let update_res = data::update_tracking_settings(|settings| {
                if let Some(preset) = req.get("preset").and_then(Value::as_str) {
                    return settings.apply_preset(preset);
                }
                let kind = req.get("kind").and_then(Value::as_str);
                let name = req.get("name").and_then(Value::as_str).ok_or("missing `name`")?;
                let enabled = req.get("enabled").and_then(Value::as_bool).ok_or("missing `enabled` bool")?;
                settings.set_by_name(kind, name, enabled)
            });
            match update_res.and_then(|_| view::current_data_json()) {
                Ok(state) => (200, state),
                Err(err) => (400, json!({"error": err})),
            }
        }
        ("POST", "/api/provider") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let cfg = match cloud_chat::preview_update(&req) {
                Ok(c) => c,
                Err(err) => return (400, json!({"error": err})),
            };
            if cfg.provider.is_cloud() {
                let tf_cfg = two_factor::load_config();
                if !tf_cfg.is_enrolled() {
                    return (
                        412,
                        json!({
                            "code": "PHONE_REQUIRED",
                            "error": "Add and verify your phone number with 2FA in Settings before switching to a cloud AI provider.",
                        }),
                    );
                }
                let token = req
                    .get("verification_token")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !two_factor::consume_switch_token(token) {
                    return (
                        403,
                        json!({
                            "code": "TWO_FACTOR_REQUIRED",
                            "phone_masked": tf_cfg.masked_phone(),
                            "error": "SMS 2FA confirmation required before switching from Local SLM to a cloud AI provider.",
                        }),
                    );
                }
            }
            match cloud_chat::save_config(&cfg).and_then(|_| view::current_data_json()) {
                Ok(state) => (200, state),
                Err(err) => (400, json!({"error": err})),
            }
        }
        ("POST", "/api/2fa/credentials") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            match two_factor::update_vonage_credentials(&req).and_then(|_| view::current_data_json()) {
                Ok(state) => (200, state),
                Err(err) => (400, json!({"error": err})),
            }
        }
        ("POST", "/api/2fa/enroll/start") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let phone = req.get("phone").and_then(Value::as_str).unwrap_or_default();
            match two_factor::start_enroll(phone, Some(&req)) {
                Ok((challenge_id, phone_masked)) => (
                    200,
                    json!({
                        "ok": true,
                        "challenge_id": challenge_id,
                        "phone_masked": phone_masked,
                    }),
                ),
                Err(err) => (400, json!({ "ok": false, "error": err })),
            }
        }
        ("POST", "/api/2fa/enroll/verify") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let challenge_id = req.get("challenge_id").and_then(Value::as_str).unwrap_or_default();
            let code = req.get("code").and_then(Value::as_str).unwrap_or_default();
            match two_factor::verify_enroll(challenge_id, code).and_then(|_| view::current_data_json()) {
                Ok(state) => (200, state),
                Err(err) => (400, json!({ "ok": false, "error": err })),
            }
        }
        ("POST", "/api/2fa/remove") => match two_factor::remove_phone().and_then(|_| view::current_data_json()) {
            Ok(state) => (200, state),
            Err(err) => (400, json!({ "ok": false, "error": err })),
        },
        ("POST", "/api/2fa/switch/start") => {
            let req = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
            let provider_name = req.get("provider_name").and_then(Value::as_str).unwrap_or_default();
            match two_factor::start_cloud_switch(provider_name) {
                Ok((challenge_id, phone_masked)) => (
                    200,
                    json!({
                        "ok": true,
                        "challenge_id": challenge_id,
                        "phone_masked": phone_masked,
                    }),
                ),
                Err(two_factor::SwitchStartError::PhoneRequired) => (
                    412,
                    json!({
                        "ok": false,
                        "code": "PHONE_REQUIRED",
                        "error": "Add and verify your phone number with 2FA in Settings first.",
                    }),
                ),
                Err(two_factor::SwitchStartError::Failed(err)) => (400, json!({ "ok": false, "error": err })),
            }
        }
        ("POST", "/api/2fa/switch/verify") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let challenge_id = req.get("challenge_id").and_then(Value::as_str).unwrap_or_default();
            let code = req.get("code").and_then(Value::as_str).unwrap_or_default();
            match two_factor::verify_cloud_switch(challenge_id, code) {
                Ok(verification_token) => (
                    200,
                    json!({
                        "ok": true,
                        "verification_token": verification_token,
                    }),
                ),
                Err(err) => (400, json!({ "ok": false, "error": err })),
            }
        }
        ("POST", "/api/provider/test") => {
            let req = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
            let mut cfg = cloud_chat::load_config();
            if let Some(p) = req.get("provider").and_then(Value::as_str) {
                match cloud_chat::ChatProviderKind::parse(p) {
                    Ok(kind) => cfg.provider = kind,
                    Err(err) => return (400, json!({"error": err})),
                }
            }
            if let Some(k) = req.get("api_key").and_then(Value::as_str)
                && !k.trim().is_empty()
            {
                cfg.api_key = k.trim().to_string();
            }
            if let Some(m) = req.get("model").and_then(Value::as_str) {
                cfg.model = cloud_chat::normalize_model(cfg.provider, m);
            }
            if let Some(u) = req.get("base_url").and_then(Value::as_str) {
                cfg.base_url = u.trim().to_string();
            }
            match cloud_chat::test_connection(&cfg) {
                Ok(message) => (200, json!({ "ok": true, "message": message })),
                Err(err) => (400, json!({ "ok": false, "error": err })),
            }
        }
        ("POST", "/api/chat") => {
            let Ok(req) = serde_json::from_slice::<Value>(body) else {
                return (400, json!({"error": "invalid JSON body"}));
            };
            let question = req.get("question").and_then(Value::as_str).unwrap_or_default().trim();
            if question.is_empty() {
                return (400, json!({"error": "enter a question first"}));
            }
            let view_mode = match req.get("view").and_then(Value::as_str) {
                Some("long") => View::LongTerm,
                _ => View::Now,
            };
            let history = parse_history(req.get("history"));
            match run_chat_query(question, view_mode, &history) {
                Ok(reply) => (200, reply),
                Err(err) => (500, json!({"error": err})),
            }
        }
        _ => (404, json!({"error": "not found"})),
    }
}

fn parse_history(val: Option<&Value>) -> Vec<ChatTurn> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let str_vec = |item: &Value, key: &str, max_items: usize| -> Vec<String> {
        item.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(max_items)
            .filter_map(Value::as_str)
            .map(|s| s.trim().chars().take(320).collect::<String>())
            .filter(|s| !s.is_empty())
            .collect()
    };
    arr.iter()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter_map(|item| {
            let role = item.get("role").and_then(Value::as_str)?.trim().to_ascii_lowercase();
            if role != "user" && role != "assistant" {
                return None;
            }
            let content = item.get("content").and_then(Value::as_str)?.trim();
            if content.is_empty() {
                return None;
            }
            let bounded: String = content.chars().take(1200).collect();
            let lens = item.get("lens").and_then(Value::as_str).map(|s| s.trim().to_string());
            let diagnosis = item.get("diagnosis").and_then(Value::as_str).map(|s| s.trim().to_string());
            let evidence = str_vec(item, "evidence", 6);
            let actions = str_vec(item, "actions", 4);
            Some(ChatTurn { role, content: bounded, lens, diagnosis, evidence, actions })
        })
        .collect()
}

/// Executes the full Personal Twin Chat pipeline:
/// 1. Loads sealed `Record`s + `XBatch`es and filters by `TrackingSettings`.
/// 2. Computes deterministic `TwinDigest` metrics & animated chart `visuals` in Rust.
/// 3. If the user explicitly opted into a BYOK External Analyst (`Gemini` / `Claude` /
///    `OpenAI` / `Custom`), queries that provider with the privacy-scrubbed Twin dossier
///    and multi-turn `history`, attaching deterministic charts alongside the reply.
/// 4. Otherwise runs Atoshi's 100% private local calibrated SLM (`Qwen3-0.6B` / `Model2Vec`).
pub fn run_chat_query(question: &str, view_mode: View, history: &[ChatTurn]) -> Result<Value, String> {
    let started = Instant::now();
    let key = key::store_key().map_err(|e| e.to_string())?;
    let all_records = data::load_enriched_records().map_err(|e| format!("store: {e}"))?;
    let settings = data::tracking_settings();
    let records = settings.filter_records(&all_records);
    let batches = if settings.is_category_enabled(Category::Social) {
        XLog::open(paths::data_dir().join("x"), &key).and_then(|l| l.read_all()).unwrap_or_default()
    } else {
        Vec::new()
    };

    let digest = TwinDigest::build(&records, &batches, SystemTime::now(), view_mode, &show::local_hour);
    let decider = ActiveDecider::current(None);
    let (_, backend_label) = active_backend(None);
    let provider_cfg = cloud_chat::load_config();
    let view_str = match view_mode {
        View::Now => "now",
        View::LongTerm => "long",
    };

    if provider_cfg.is_cloud_ready() && digest.total_attended_secs >= 5.0 {
        let lens = route_question(&decider, question);
        let reply = cloud_chat::query_cloud(&provider_cfg, &digest, question, history)?;
        let meta_turn = is_conversational_meta(question, history);
        let visuals = if meta_turn { Vec::new() } else { digest.build_visuals(lens) };
        let follow_ups = if reply.follow_ups.is_empty() {
            digest.suggest_follow_ups(lens)
        } else {
            reply.follow_ups
        };
        let latency_ms = started.elapsed().as_millis() as u64;
        return Ok(json!({
            "lens": lens.title(),
            "style": if meta_turn || (reply.evidence.is_empty() && reply.actions.is_empty()) { "chat" } else { "report" },
            "diagnosis": reply.diagnosis,
            "confidence_pct": (digest.confidence * 100.0).round() as u8,
            "headline": reply.headline,
            "slm_note": reply.takeaway,
            "evidence": reply.evidence,
            "actions": reply.actions,
            "visuals": visuals,
            "follow_ups": follow_ups,
            "backend": provider_cfg.active_label(&backend_label),
            "provider": provider_cfg.provider.as_str(),
            "is_cloud": true,
            "latency_ms": latency_ms,
            "view": view_str,
        }));
    }

    let analysis = analyze_question_with_history(&decider, &digest, question, history);
    let latency_ms = started.elapsed().as_millis() as u64;
    let mut out = analysis.to_json();
    out["backend"] = json!(backend_label);
    out["provider"] = json!("local");
    out["is_cloud"] = json!(false);
    out["latency_ms"] = json!(latency_ms);
    out["view"] = json!(view_str);
    Ok(out)
}

fn read_http_request(stream: &mut TcpStream) -> Result<(String, String, String, Vec<(String, String)>, Vec<u8>), String> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("empty HTTP request".into());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 16 * 1024 {
            return Err("HTTP headers too large".into());
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let req_line = lines.next().ok_or("missing request line")?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().ok_or("missing method")?.to_string();
    let raw_path = parts.next().ok_or("missing path")?.to_string();
    let path = raw_path.split('?').next().unwrap_or(&raw_path).to_string();

    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim().to_string(), v.trim().to_string());
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.parse::<usize>().unwrap_or(0);
            }
            headers.push((k, v));
        }
    }
    if content_length > 64 * 1024 {
        return Err("HTTP body exceeds 64 KB limit".into());
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    Ok((method, raw_path, path, headers, body))
}

fn write_http_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) -> Result<(), String> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        412 => "Precondition Failed",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, X-Atoshi-Token\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .map_err(|e| e.to_string())
}

/// `atoshi settings [status | enable <class> | disable <class> | preset <all|work_focus|privacy_strict>]`
pub fn settings_cmd(args: &[String]) -> ExitCode {
    const USAGE: &str =
        "usage: atoshi settings [status | enable <Class> | disable <Class> | preset <all|work_focus|privacy_strict>]";
    match args.first().map(String::as_str) {
        None | Some("status" | "list") => {
            let s = data::tracking_settings();
            let (enabled, total) = s.enabled_counts();
            println!("Tracked classes   {enabled}/{total} enabled");
            let fmt_set = |items: Vec<&str>| if items.is_empty() { "none".into() } else { items.join(", ") };
            println!(
                "Muted Categories  {}",
                fmt_set(s.disabled_categories.iter().map(|c| c.name()).collect())
            );
            println!(
                "Muted Intents     {}",
                fmt_set(s.disabled_intents.iter().map(|i| i.name()).collect())
            );
            println!(
                "Muted Activities  {}",
                fmt_set(s.disabled_activities.iter().map(|a| a.name()).collect())
            );
            ExitCode::SUCCESS
        }
        Some(cmd @ ("enable" | "disable")) => {
            let Some(name) = args.get(1).map(String::as_str) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            let enable = cmd == "enable";
            match data::update_tracking_settings(|s| s.set_by_name(None, name, enable)) {
                Ok(s) => {
                    let (en, tot) = s.enabled_counts();
                    println!("Class `{name}` {} ({en}/{tot} classes tracked).", if enable { "enabled" } else { "disabled" });
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("atoshi settings: {err}");
                    ExitCode::from(2)
                }
            }
        }
        Some("preset") => {
            let Some(preset) = args.get(1).map(String::as_str) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            match data::update_tracking_settings(|s| s.apply_preset(preset)) {
                Ok(s) => {
                    let (en, tot) = s.enabled_counts();
                    println!("Applied preset `{preset}` ({en}/{tot} classes tracked).");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("atoshi settings: {err}");
                    ExitCode::from(2)
                }
            }
        }
        Some("reset") => match data::update_tracking_settings(|s| s.apply_preset("all")) {
            Ok(_) => {
                println!("Reset class tracking: all 28 classes enabled.");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("atoshi settings: {err}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `atoshi chat [--long] <question...>`
pub fn chat_cmd(args: &[String]) -> ExitCode {
    let mut view_mode = View::Now;
    let mut words = Vec::new();
    for arg in args {
        if arg == "--long" {
            view_mode = View::LongTerm;
        } else if arg == "-h" || arg == "--help" {
            println!("usage: atoshi chat [--long] <question>");
            return ExitCode::SUCCESS;
        } else {
            words.push(arg.as_str());
        }
    }
    let question = words.join(" ");
    if question.trim().is_empty() {
        eprintln!("usage: atoshi chat [--long] <question>");
        return ExitCode::from(2);
    }
    match run_chat_query(&question, view_mode, &[]) {
        Ok(res) => {
            println!(
                "[{} · {} · {} · {}% conf · {} ms]",
                res["lens"].as_str().unwrap_or("Twin"),
                res["diagnosis"].as_str().unwrap_or(""),
                res["backend"].as_str().unwrap_or("Local SLM"),
                res["confidence_pct"].as_u64().unwrap_or(0),
                res["latency_ms"].as_u64().unwrap_or(0)
            );
            println!("\n{}\n", res["headline"].as_str().unwrap_or("").replace("**", ""));
            if let Some(note) = res["slm_note"].as_str() {
                println!("SLM Takeaway: {note}\n");
            }
            if let Some(ev) = res["evidence"].as_array()
                && !ev.is_empty()
            {
                println!("Evidence:");
                for item in ev.iter().filter_map(Value::as_str) {
                    println!("  • {item}");
                }
            }
            if let Some(acts) = res["actions"].as_array()
                && !acts.is_empty()
            {
                println!("\nNext Moves:");
                for (idx, item) in acts.iter().filter_map(Value::as_str).enumerate() {
                    println!("  {}. {item}", idx + 1);
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("atoshi chat: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_token_check_rejects_empty_and_mismatched_tokens() {
        assert!(constant_time_eq(b"abcdef1234", b"abcdef1234"));
        assert!(!constant_time_eq(b"", b""));
        assert!(!constant_time_eq(b"abcdef1234", b"abcdef1235"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }

    #[test]
    fn dispatch_rejects_malformed_json_and_unknown_routes() {
        let (code_404, _) = dispatch_api("GET", "/api/unknown", b"");
        assert_eq!(code_404, 404);
        let (code_400, _) = dispatch_api("POST", "/api/chat", b"not-json");
        assert_eq!(code_400, 400);
        let (code_empty, _) = dispatch_api("POST", "/api/chat", br#"{"question":"   "}"#);
        assert_eq!(code_empty, 400);
    }

    #[test]
    fn switching_to_cloud_provider_requires_verified_phone_and_2fa_token() {
        let tmp = std::env::temp_dir().join(format!(
            "atoshi-2fa-gate-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        // Safety: isolated test temp dir for ATOSHI_DATA_DIR.
        unsafe {
            std::env::set_var("ATOSHI_DATA_DIR", &tmp);
        }

        // 1. Without a verified phone number, switching to a cloud provider returns 412 PHONE_REQUIRED.
        let cloud_req = br#"{"provider":"gemini","api_key":"AIza-test-key","risk_accepted":true}"#;
        let (status, body) = dispatch_api("POST", "/api/provider", cloud_req);
        assert_eq!(status, 412);
        assert_eq!(body["code"], "PHONE_REQUIRED");

        // 2. Starting cloud switch 2FA without a phone also returns 412 PHONE_REQUIRED.
        let (sw_status, sw_body) = dispatch_api("POST", "/api/2fa/switch/start", br#"{"provider_name":"Google Gemini"}"#);
        assert_eq!(sw_status, 412);
        assert_eq!(sw_body["code"], "PHONE_REQUIRED");

        // 3. Once a phone is saved, switching to cloud without a verification_token returns 403 TWO_FACTOR_REQUIRED
        //    and includes only the masked phone (dots + last 3 digits).
        two_factor::save_config(&two_factor::TwoFactorConfig {
            phone_digits: "491701234567".into(),
            vonage_api_key: String::new(),
            vonage_api_secret: String::new(),
            vonage_from: String::new(),
        })
        .unwrap();
        let (status_403, body_403) = dispatch_api("POST", "/api/provider", cloud_req);
        assert_eq!(status_403, 403);
        assert_eq!(body_403["code"], "TWO_FACTOR_REQUIRED");
        assert_eq!(body_403["phone_masked"], "•••••••••567");
        assert!(!body_403.to_string().contains("491701234567"));

        // 4. Switching back to Local SLM always works without 2FA.
        let (local_status, _) = dispatch_api("POST", "/api/provider", br#"{"provider":"local"}"#);
        assert_eq!(local_status, 200);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
