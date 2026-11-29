//! The Agent bridge: a minimal MCP server (JSON-RPC 2.0) with two tools, `ask`
//! and `read`. `atoshi mcp` is launched by an Agent over stdio and relays each
//! line to the app, which answers from the Twin (ADR 0005).

use std::io::{self, BufRead, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::SystemTime;

use atoshi_core::answers::{self, Level, Part};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::{Store, Twin, View};
use serde_json::{Value, json};

use crate::agent::{self, Agent};
use crate::backends::{ActiveDecider, BackendMode};
use crate::relay::{read_frame, write_frame};
use crate::{access, data, key, paths};

const INSTRUCTIONS: &str = "Atoshi is the user's own Twin, built on their computer from how they browse. \
Use `ask` to have it choose or rank options by the user's taste without learning the taste itself; \
use `read` for a summary. You get totals only, never sites, authors or page text.";

/// `atoshi mcp`: stdio (one JSON-RPC message per line) ⇄ the app's socket.
pub fn relay() -> ExitCode {
    let mut socket = match UnixStream::connect(paths::socket()) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("atoshi mcp: Atoshi is not running ({error})");
            return ExitCode::FAILURE;
        }
    };
    let hello = json!({"type": "hello", "relay": "mcp", "agent_pid": std::os::unix::process::parent_id()});
    if write_frame(&mut socket, hello.to_string().as_bytes()).is_err() {
        return ExitCode::FAILURE;
    }
    if let Ok(mut from_app) = socket.try_clone() {
        std::thread::spawn(move || {
            let mut stdout = io::stdout().lock();
            while let Ok(Some(frame)) = read_frame(&mut from_app) {
                if stdout.write_all(&frame).and_then(|()| stdout.write_all(b"\n")).and_then(|()| stdout.flush()).is_err() {
                    break;
                }
            }
        });
    }
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() && write_frame(&mut socket, line.as_bytes()).is_err() {
            break;
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
    ExitCode::SUCCESS
}

/// Serves one Agent's connection inside the app. Only connections from our
/// own relay are served; the Agent is the program that launched it.
pub fn serve(mut stream: UnixStream) {
    let Some(agent) = agent::behind(&stream) else {
        eprintln!("atoshi: refused an Agent connection that did not come through `atoshi mcp`");
        return;
    };
    eprintln!("atoshi: {} connected ({})", agent.name, agent.program);
    while let Ok(Some(frame)) = read_frame(&mut stream) {
        let Ok(message) = serde_json::from_slice::<Value>(&frame) else { continue };
        if let Some(response) = respond(&message, &agent)
            && write_frame(&mut stream, response.to_string().as_bytes()).is_err()
        {
            return;
        }
    }
}

/// The JSON-RPC response to one message; `None` for notifications.
pub fn respond(message: &Value, agent: &Agent) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(json!("2025-06-18")),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "atoshi", "version": env!("CARGO_PKG_VERSION")},
            "instructions": INSTRUCTIONS,
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => Ok(call(&params, agent)),
        _ => Err(json!({"code": -32601, "message": format!("method not found: {method}")})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
    })
}

fn tools() -> Value {
    json!([
        {
            "name": "ask",
            "description": "Ask the user's Twin to choose or rank your options by the user's taste, without learning the taste itself. Give 2 to 16 options (e.g. headlines, products, formats). Atoshi answers on the user's computer with a ranking and rounded probabilities.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "question": {"type": "string", "description": "What you want to decide, e.g. 'Which of these articles would the user enjoy most?'"},
                    "options": {"type": "array", "items": {"type": "string"}, "minItems": 2, "maxItems": answers::MAX_OPTIONS},
                    "purpose": {"type": "string", "description": "Why you are asking; shown to the user."}
                },
                "required": ["question", "options", "purpose"]
            }
        },
        {
            "name": "read",
            "description": "Read a summary of one part of the user's Twin: totals only, never sites, authors or page text. 'coarse' gives words; 'detailed' gives rounded shares.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "part": {"type": "string", "enum": ["taste", "habits", "time", "x_mirror"]},
                    "level": {"type": "string", "enum": ["coarse", "detailed"], "default": "coarse"},
                    "purpose": {"type": "string", "description": "Why you are asking; shown to the user."}
                },
                "required": ["part", "purpose"]
            }
        }
    ])
}

fn call(params: &Value, agent: &Agent) -> Value {
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
    let purpose = arguments.get("purpose").and_then(Value::as_str).unwrap_or_default().to_string();
    let answer = match params.get("name").and_then(Value::as_str) {
        Some("ask") => ask(&arguments).map(|answer| ("ask".to_string(), answer)),
        Some("read") => read(&arguments),
        other => Err(format!("unknown tool {other:?}")),
    };
    let outcome = answer.and_then(|(what, answer)| access::authorize(agent, &what, &purpose, answer));
    match outcome {
        Ok(value) => json!({"content": [{"type": "text", "text": value.to_string()}], "structuredContent": value, "isError": false}),
        Err(message) => json!({"content": [{"type": "text", "text": message}], "isError": true}),
    }
}

fn ask(arguments: &Value) -> Result<Value, String> {
    let question = arguments
        .get("question")
        .and_then(Value::as_str)
        .unwrap_or("Which option best fits the user?");
    let options: Vec<String> = arguments
        .get("options")
        .and_then(Value::as_array)
        .ok_or("`options` must be a list of strings")?
        .iter()
        .filter_map(|option| option.as_str().map(String::from))
        .collect();
    let twin = twin()?;
    let decider = ActiveDecider::current(None);
    let ranking = if matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) {
        answers::ask_with_decider(&twin, &decider, question, &options)?
    } else {
        let (model, topics) = data::topic_model().ok_or("Atoshi's Topic model is not installed")?;
        answers::ask(&twin, model, topics, &options)?
    };
    Ok(json!({
        "best": options[ranking[0].0],
        "backend": decider.resolved.name(),
        "ranking": ranking
            .iter()
            .map(|(index, p)| json!({"option": options[*index], "probability": (f64::from(*p) * 100.0).round() / 100.0}))
            .collect::<Vec<_>>(),
    }))
}

/// The summary and what it covers, e.g. `read:taste:coarse`.
fn read(arguments: &Value) -> Result<(String, Value), String> {
    let part_name = arguments.get("part").and_then(Value::as_str).unwrap_or_default();
    let part = Part::parse(part_name).ok_or("`part` must be taste, habits, time or x_mirror")?;
    let (level, level_name) = match arguments.get("level").and_then(Value::as_str) {
        Some("detailed") => (Level::Detailed, "detailed"),
        _ => (Level::Coarse, "coarse"),
    };
    let summary = if part == Part::XMirror {
        let batches = if !data::tracking_settings().is_category_enabled(atoshi_core::Category::Social) {
            Vec::new()
        } else {
            let log = key::store_key()
                .and_then(|key| XLog::open(paths::data_dir().join("x"), &key))
                .map_err(|error| format!("cannot open the X log: {error}"))?;
            log.read_all().map_err(|error| format!("cannot read the X log: {error}"))?
        };
        answers::read_mirror(&Mirror::build(&batches, SystemTime::now(), View::Now), level)
    } else {
        answers::read(&twin()?, part, level)
    };
    Ok((format!("read:{part_name}:{level_name}"), summary))
}

/// The Twin as of now (the last 28 days), read fresh from the store and filtered by Settings.
fn twin() -> Result<Twin, String> {
    let store = key::store_key()
        .and_then(|key| Store::open(paths::data_dir().join("episodes"), &key))
        .map_err(|error| format!("cannot open the store: {error}"))?;
    let all_records = store.read_all().map_err(|error| format!("cannot read the store: {error}"))?;
    let records = data::tracking_settings().filter_records(&all_records);
    Ok(Twin::build(&records, SystemTime::now(), View::Now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Agent {
        Agent { pid: 1, program: "/usr/local/bin/claude".into(), name: "Claude Code".into(), signed_by: None }
    }

    fn respond(message: &Value) -> Option<Value> {
        super::respond(message, &agent())
    }

    #[test]
    fn initialize_echoes_the_protocol_version_and_lists_two_tools() {
        let init = respond(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
        let list = respond(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names, ["ask", "read"]);
    }

    #[test]
    fn notifications_get_no_response_and_unknown_methods_an_error() {
        assert!(respond(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
        let unknown = respond(&json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"})).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn more_than_sixteen_options_is_an_error_result() {
        let options: Vec<String> = (0..17).map(|i| format!("o{i}")).collect();
        let call = respond(&json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "ask", "arguments": {"question": "q", "options": options, "purpose": "test"}}}))
        .unwrap();
        assert_eq!(call["result"]["isError"], true);
    }
}
