//! The Twin Oracle & local loopback UI server (`127.0.0.1` only).
//!
//! Lets the user ask open-ended or option-ranking questions directly in the
//! Twin dashboard (e.g., "What is my favorite movie?", "What book should I read
//! next?", "What music fits my coding sessions?") and infers calibrated answers
//! on-device from their Twin + X Mirror using the active Decision Model.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime};

use atoshi_core::answers::MAX_OPTIONS;
use atoshi_core::decision::{DecisionModel, softmax};
use atoshi_core::store::random_bytes;
use atoshi_core::twin::{Twin, View};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::ContentType;
use serde_json::{Value, json};

use crate::backends::{ActiveDecider, BackendMode};
use crate::{data, key, paths, view};

struct CandidatePool {
    domain: &'static str,
    criterion: String,
    options: Vec<String>,
}

/// Starts a background loopback-only (`127.0.0.1:0`) Oracle HTTP endpoint once
/// per app process, protected by a per-session 128-bit token (`X-Atoshi-Token`).
pub fn ensure_background_server() -> Option<(String, String)> {
    static SERVER: OnceLock<Option<(String, String)>> = OnceLock::new();
    SERVER
        .get_or_init(|| {
            let listener = TcpListener::bind("127.0.0.1:0").ok()?;
            let port = listener.local_addr().ok()?.port();
            let token = hex_token();
            let url = format!("http://127.0.0.1:{port}");
            let tok_clone = token.clone();
            let url_clone = url.clone();
            std::thread::spawn(move || accept_loop(listener, &url_clone, &tok_clone));
            Some((url, token))
        })
        .clone()
}

/// `atoshi ui [--port 8787] [--no-open]`: serves the interactive Twin dashboard on `127.0.0.1`.
pub fn serve_cli(args: &[String]) -> ExitCode {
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
    let token = hex_token();
    let base_url = format!("http://127.0.0.1:{actual_port}");
    let launch_url = format!("{base_url}/?token={token}");
    println!("Atoshi Twin UI running locally at {launch_url}");
    println!("Press Ctrl-C to stop.");
    if open_browser && cfg!(target_os = "macos") {
        let _ = std::process::Command::new("/usr/bin/open").arg(&launch_url).spawn();
    }
    accept_loop(listener, &base_url, &token);
    ExitCode::SUCCESS
}

fn hex_token() -> String {
    random_bytes::<16>()
        .unwrap_or([0x4a; 16])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn accept_loop(listener: TcpListener, base_url: &str, token: &str) {
    for stream in listener.incoming().flatten() {
        let base_url = base_url.to_string();
        let token = token.to_string();
        std::thread::spawn(move || handle_http(stream, &base_url, &token));
    }
}

fn handle_http(mut stream: TcpStream, base_url: &str, token: &str) {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut buf = vec![0u8; 65_536];
    let Ok(n) = stream.read(&mut buf) else { return };
    if n == 0 {
        return;
    }
    let raw = &buf[..n];
    let Some(sep) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return };
    let head = String::from_utf8_lossy(&raw[..sep]);
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or_default();
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or("/");

    let mut content_len = 0usize;
    let mut supplied_token = String::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k_low = k.trim().to_ascii_lowercase();
            if k_low == "content-length" {
                content_len = v.trim().parse::<usize>().unwrap_or(0).min(65_536);
            } else if k_low == "x-atoshi-token" {
                supplied_token = v.trim().to_string();
            }
        }
    }

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, X-Atoshi-Token\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if method == "GET" && (target == "/" || target.starts_with("/?")) {
        let query_tok = target
            .split_once("token=")
            .map(|(_, rest)| rest.split('&').next().unwrap_or_default())
            .unwrap_or_default();
        if query_tok != token && supplied_token != token {
            write_http(&mut stream, 403, "text/plain; charset=utf-8", b"Forbidden: missing local session token");
            return;
        }
        match view::current_page_with_oracle(Some((base_url, token))) {
            Ok(html) => write_http(&mut stream, 200, "text/html; charset=utf-8", html.as_bytes()),
            Err(err) => write_http(&mut stream, 500, "text/plain; charset=utf-8", err.as_bytes()),
        }
        return;
    }

    if method == "POST" && target == "/api/ask" {
        if supplied_token != token {
            let err = json!({"error": "invalid local session token"}).to_string();
            write_http(&mut stream, 403, "application/json", err.as_bytes());
            return;
        }
        let mut body = raw[sep + 4..].to_vec();
        while body.len() < content_len {
            let mut chunk = [0u8; 4096];
            let Ok(read_n) = stream.read(&mut chunk) else { break };
            if read_n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read_n]);
        }
        let payload: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let question = payload.get("question").and_then(Value::as_str).unwrap_or_default().trim();
        let view_mode = match payload.get("view").and_then(Value::as_str) {
            Some("long") => View::LongTerm,
            _ => View::Now,
        };
        let custom_opts: Vec<String> = payload
            .get("options")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(MAX_OPTIONS)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        let reply = match run_live_ask(question, &custom_opts, view_mode) {
            Ok(val) => val,
            Err(err) => json!({"error": err}),
        };
        write_http(&mut stream, 200, "application/json", reply.to_string().as_bytes());
        return;
    }

    write_http(&mut stream, 404, "text/plain; charset=utf-8", b"Not Found");
}

fn write_http(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
}

fn run_live_ask(question: &str, custom_options: &[String], view_mode: View) -> Result<Value, String> {
    if question.is_empty() {
        return Err("Ask a question first, e.g. 'What is my favorite movie?'".into());
    }
    let records = data::load_enriched_records()?;
    let now = SystemTime::now();
    let mut twin = Twin::build(&records, now, view_mode);
    if twin.root.weight <= 0.0 && view_mode == View::Now {
        twin = Twin::build(&records, now, View::LongTerm);
    }
    let batches = key::store_key()
        .and_then(|k| XLog::open(paths::data_dir().join("x"), &k))
        .and_then(|log| log.read_all())
        .unwrap_or_default();
    let mirror = Mirror::build(&batches, now, twin.view);
    Ok(infer(&twin, &mirror, question, custom_options))
}

/// Infers a calibrated ranking for an open-ended or custom-options question over `(twin, mirror)`.
pub fn infer(twin: &Twin, mirror: &Mirror, question: &str, custom_options: &[String]) -> Value {
    let started = Instant::now();
    let pool = build_candidate_pool(question, custom_options);
    let evidence = rich_twin_evidence(twin, mirror);
    let refs: Vec<&str> = pool.options.iter().map(String::as_str).collect();

    let decider = ActiveDecider::current(None);
    let (probs, backend_tag) = if matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) && twin.root.weight > 0.0 {
        let p = decider.decide(&evidence, &pool.criterion, &refs);
        (p, decider.resolved.label().to_string())
    } else {
        let p = local_semantic_rank(twin, mirror, &pool.criterion, &pool.options);
        let tag = if data::topic_model().is_some() {
            "Offline · Model2Vec + Twin Taste".to_string()
        } else {
            "Offline · Twin Taste Profile".to_string()
        };
        (p, tag)
    };

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut indexed: Vec<(usize, f32)> = probs.into_iter().enumerate().collect();
    indexed.sort_by(|a, b| b.1.total_cmp(&a.1));

    let best_idx = indexed.first().map(|(i, _)| *i).unwrap_or(0);
    let best_prob = indexed.first().map(|(_, p)| *p).unwrap_or(0.0);
    let why = explain_evidence(twin, mirror);

    json!({
        "domain": pool.domain,
        "question": question,
        "winner": pool.options[best_idx],
        "confidence": (f64::from(best_prob) * 1000.0).round() / 1000.0,
        "backend": backend_tag,
        "latency_ms": elapsed_ms.round() as u64,
        "why": why,
        "evidence": evidence,
        "ranking": indexed.iter().map(|(idx, p)| json!({
            "option": pool.options[*idx],
            "probability": (f64::from(*p) * 1000.0).round() / 1000.0,
        })).collect::<Vec<_>>(),
    })
}

fn build_candidate_pool(question: &str, custom_options: &[String]) -> CandidatePool {
    if custom_options.len() >= 2 {
        return CandidatePool {
            domain: "Custom Choice",
            criterion: format!("User asks their Twin: '{question}'"),
            options: custom_options.iter().take(MAX_OPTIONS).cloned().collect(),
        };
    }
    if let Some(parsed) = extract_inline_choices(question) {
        return CandidatePool {
            domain: "Direct Comparison",
            criterion: format!("User asks their Twin to choose: '{question}'"),
            options: parsed,
        };
    }

    let q = question.to_ascii_lowercase();
    if ["movie", "film", "cinema", "watch tonight", "director", "imax", "thriller", "sci-fi", "anime"]
        .iter()
        .any(|kw| q.contains(kw))
    {
        return CandidatePool {
            domain: "Cinema & Film Inference",
            criterion: format!("User asks their Twin: '{question}' — infer the movie style & pick that best fits their Twin."),
            options: vec![
                "Cerebral Sci-Fi & Machine Consciousness (Arrival · Ex Machina · Blade Runner 2049)".into(),
                "Systems, Science & High-Stakes Craft Drama (Oppenheimer · The Social Network · Interstellar)".into(),
                "Investigative & Cyber-Espionage Thriller (Sneakers · Citizenfour · Spotlight)".into(),
                "Architectural Symmetry & Indie Literary Wit (The Grand Budapest Hotel · Past Lives · Paterson)".into(),
                "Hand-Crafted Atmospheric Animation (Spirited Away · Your Name · Spider-Verse)".into(),
                "Observational Mastery & Edge-of-Seat Documentary (Free Solo · Jiro Dreams of Sushi · Senna)".into(),
            ],
        };
    }

    if ["book", "novel", "read next", "author", "non-fiction", "essay"].iter().any(|kw| q.contains(kw)) {
        return CandidatePool {
            domain: "Book & Long-Read Inference",
            criterion: format!("User asks their Twin: '{question}' — infer the book or reading style they would genuinely finish."),
            options: vec![
                "Hard Systems Sci-Fi & Speculative Philosophy (Ted Chiang's Exhalation · Project Hail Mary)".into(),
                "Engineering History & Computing Craft (The Soul of a New Machine · Designing Data-Intensive Applications)".into(),
                "Deep Infrastructure, Cities & Institutional History (The Power Broker · Seeing Like a State)".into(),
                "Investigative Tech & Cryptography Non-Fiction (Countdown to Zero Day · Tracers in the Dark)".into(),
                "Design, Minimalism & Creative Process Essays (The Design of Everyday Things · Shape of Design)".into(),
                "Fast-Paced Literary Mystery & Espionage Fiction (Tinker Tailor Soldier Spy)".into(),
            ],
        };
    }

    if ["music", "song", "album", "playlist", "soundtrack", "listen", "audio", "genre"]
        .iter()
        .any(|kw| q.contains(kw))
    {
        return CandidatePool {
            domain: "Music & Audio Vibe",
            criterion: format!("User asks their Twin: '{question}' — infer the music or audio vibe matching their taste and focus rhythm."),
            options: vec![
                "Minimal Dub-Techno & Modular Ambient Synth (steady pulse, zero vocals for deep focus)".into(),
                "Modern Neo-Classical & Cinematic Film Scores (Nils Frahm · Ólafur Arnalds · Hans Zimmer)".into(),
                "Cool Modal & Late-Night Acoustic Jazz Trio (Bill Evans · Miles Davis · Ryo Fukui)".into(),
                "Instrumental Lo-Fi Hip-Hop & Warm Beats (relaxed medium-tempo coding flow)".into(),
                "Indie Electronic & Alt-Rock Releases (curated album listening)".into(),
                "In-Depth Engineering & Founder History Podcasts (conversational long-form audio)".into(),
            ],
        };
    }

    if ["break", "relax", "tired", "rest", "10 min", "5 min", "recharge", "step away"]
        .iter()
        .any(|kw| q.contains(kw))
    {
        return CandidatePool {
            domain: "Smart Recharge & Break",
            criterion: format!("User asks their Twin: '{question}' — obey break/non-work constraints first, then match secondary interests."),
            options: vec![
                "Step away from screens: 10-minute walk + espresso/tea reset (zero notifications)".into(),
                "Short 6-minute visual craft, sports, or culinary mini-documentary (strictly non-coding)".into(),
                "One quick blitz chess puzzle or tactile brain-teaser".into(),
                "Listen to two calm instrumental tracks with eyes off the monitor".into(),
                "Skim a 3-minute non-tech curiosity essay (design, history, or travel)".into(),
            ],
        };
    }

    if ["focus", "when", "productive", "habit", "rhythm", "schedule", "distract"]
        .iter()
        .any(|kw| q.contains(kw))
    {
        return CandidatePool {
            domain: "Focus & Cognitive Rhythm",
            criterion: format!("User asks their Twin: '{question}' — diagnose their working style from focus runs, checks, and intents."),
            options: vec![
                "Deep-Block Builder: protect 40–60m uninterrupted maker sessions and batch docs/reviews afterward".into(),
                "Iterative Debugger-Researcher: alternate 25m code/test cycles with targeted documentation lookups".into(),
                "Long-Form Synthesizer: anchor mornings/evenings around deep reading before active writing".into(),
                "High-Context Switcher: cap open tabs and schedule two dedicated windows for social/message checks".into(),
            ],
        };
    }

    CandidatePool {
        domain: "Builder & Taste Archetype",
        criterion: format!("User asks their Twin: '{question}' — synthesize their overall Twin identity and taste."),
        options: vec![
            "Systems & AI Craftsman — builds local-first tools, debugs deeply, and gravitates toward rigorous specs & sci-fi".into(),
            "Design-Driven Product Builder — blends visual UI polish, rapid prototyping, and creative culture".into(),
            "Deep-Reading Researcher — prioritizes primary papers, essays, and multi-source synthesis over feeds".into(),
            "Curious Polymath Explorer — balances technical problem-solving with cinema, music, and cultural threads".into(),
        ],
    }
}

fn extract_inline_choices(question: &str) -> Option<Vec<String>> {
    let body = if let Some((_, rhs)) = question.split_once(':') { rhs } else { return None };
    let parts: Vec<String> = body
        .split([',', ';', '|'])
        .map(|s| s.trim().trim_start_matches("or ").trim().to_string())
        .filter(|s| !s.is_empty())
        .take(MAX_OPTIONS)
        .collect();
    (parts.len() >= 2).then_some(parts)
}

fn rich_twin_evidence(twin: &Twin, mirror: &Mirror) -> String {
    let pct = |s: f64| (s * 100.0).round() as u32;
    let mut topics = Vec::new();
    for cat in &twin.root.children {
        if cat.name == "Private" {
            continue;
        }
        for t in cat.children.iter().filter(|t| t.name != "Other").take(3) {
            let share = if twin.root.weight > 0.0 { t.weight / twin.root.weight } else { 0.0 };
            topics.push((t.name.clone(), share));
        }
    }
    topics.sort_by(|a, b| b.1.total_cmp(&a.1));
    let topic_strs: Vec<String> = topics.iter().take(6).map(|(n, s)| format!("{n} {}%", pct(*s))).collect();
    let cat_strs: Vec<String> = twin
        .category_shares
        .iter()
        .filter(|(c, _)| c.name() != "Private" && c.name() != "Unclassified")
        .take(4)
        .map(|(c, s)| format!("{} {}%", c.name(), pct(*s)))
        .collect();
    let fmt_strs: Vec<String> = twin
        .content_type_shares
        .iter()
        .filter(|(ct, _)| *ct != ContentType::Other)
        .take(4)
        .map(|(ct, s)| format!("{} {}%", ct.name(), pct(*s)))
        .collect();
    let intent_strs: Vec<String> = twin
        .intent_shares
        .iter()
        .take(4)
        .map(|(i, s)| format!("{} {}%", i.name(), pct(*s)))
        .collect();
    let x_topics: Vec<String> = mirror
        .facet("Topics")
        .map(|n| n.children.iter().take(3).map(|c| c.name.clone()).collect())
        .unwrap_or_default();

    format!(
        "{{categories: [{}], topics: [{}], formats: [{}], task_intents: [{}], median_focus_min: {:.0}, checks: {}, x_topics: [{}]}}",
        cat_strs.join(", "),
        topic_strs.join(", "),
        fmt_strs.join(", "),
        intent_strs.join(", "),
        (twin.focus.median_run / 60.0).round(),
        twin.checks.count,
        x_topics.join(", "),
    )
}

fn explain_evidence(twin: &Twin, mirror: &Mirror) -> String {
    if twin.root.weight <= 0.0 {
        return "Cold-start Twin: browse or run `atoshi ingest` to personalize further.".into();
    }
    let mut parts = Vec::new();
    let top_cats: Vec<String> = twin
        .category_shares
        .iter()
        .filter(|(c, _)| c.name() != "Private" && c.name() != "Unclassified")
        .take(2)
        .map(|(c, s)| format!("{} ({:.0}%)", c.name(), s * 100.0))
        .collect();
    if !top_cats.is_empty() {
        parts.push(format!("time in {}", top_cats.join(" & ")));
    }
    let top_intents: Vec<String> = twin
        .intent_shares
        .iter()
        .take(2)
        .map(|(i, s)| format!("{} ({:.0}%)", i.name(), s * 100.0))
        .collect();
    if !top_intents.is_empty() {
        parts.push(format!("intents {}", top_intents.join(", ")));
    }
    let focus_min = (twin.focus.median_run / 60.0).round() as u64;
    if focus_min > 0 {
        parts.push(format!("{focus_min}m median focus runs"));
    }
    if let Some(xt) = mirror.facet("Topics").and_then(|n| n.children.first()) {
        parts.push(format!("X interest in {}", xt.name));
    }
    format!("Inferred from {}", parts.join(" · "))
}

fn local_semantic_rank(twin: &Twin, mirror: &Mirror, criterion: &str, options: &[String]) -> Vec<f32> {
    let profile_text = format!("{} {}", rich_twin_evidence(twin, mirror), criterion).to_ascii_lowercase();
    let mut scores = vec![0.1f32; options.len()];

    if let Some((model, _)) = data::topic_model() {
        let p_vec = model.embed(&profile_text);
        for (idx, opt) in options.iter().enumerate() {
            let sim = atoshi_core::decision::cosine(&p_vec, &model.embed(opt));
            scores[idx] += sim * 2.4;
        }
    }

    // Reinforce alignment with strong Work/AI/Debugging/DeepReading vs Entertainment/Social signals
    let cat_weight = |name: &str| -> f32 {
        twin.category_shares
            .iter()
            .find(|(c, _)| c.name() == name)
            .map(|(_, s)| *s as f32)
            .unwrap_or(0.0)
    };
    let work_ai = cat_weight("Work") + cat_weight("AI") + cat_weight("Reference");
    let learn = cat_weight("Learning") + cat_weight("News");
    let ent = cat_weight("Entertainment") + cat_weight("Social");
    let long_focus = (twin.focus.median_run >= 20.0 * 60.0) as i32 as f32;

    for (idx, opt) in options.iter().enumerate() {
        let low = opt.to_ascii_lowercase();
        if ["sci-fi", "systems", "cyber", "craft", "ambient", "dub-techno", "deep-block", "ted chiang"]
            .iter()
            .any(|k| low.contains(k))
        {
            scores[idx] += work_ai * 0.9 + long_focus * 0.25;
        }
        if ["documentary", "history", "investigative", "primary", "non-fiction", "jazz", "classical"]
            .iter()
            .any(|k| low.contains(k))
        {
            scores[idx] += learn * 0.9 + long_focus * 0.2;
        }
        if ["animation", "indie", "symmetry", "polymath", "walk", "espresso"].iter().any(|k| low.contains(k)) {
            scores[idx] += ent * 0.7 + 0.15;
        }
    }

    softmax(&scores, 0.45)
}

/// `atoshi seed-demo`: populates an isolated `ATOSHI_DATA_DIR` with a realistic
/// multi-day Twin, X Mirror, and Agent Consent Ledger for instant UI previews & demos.
/// Refuses to run without `ATOSHI_DATA_DIR` so real user data is never touched.
pub fn seed_demo() -> ExitCode {
    if std::env::var_os("ATOSHI_DATA_DIR").is_none() {
        eprintln!("atoshi seed-demo: set ATOSHI_DATA_DIR=<temp-folder> first so your real Twin stays untouched");
        return ExitCode::from(2);
    }
    let res = (|| -> Result<(), String> {
        let k = key::store_key().map_err(|e| e.to_string())?;
        let store = atoshi_core::Store::open(paths::data_dir().join("episodes"), &k).map_err(|e| e.to_string())?;
        let x_log = XLog::open(paths::data_dir().join("x"), &k).map_err(|e| e.to_string())?;
        let (mut ledger, _) = atoshi_core::ledger::Ledger::open(paths::data_dir().join("ledger.sealed"), &k)
            .map_err(|e| e.to_string())?;

        let now = SystemTime::now();
        let samples: &[(&str, &str, Option<&str>, Option<&str>, u64, u64, u64, atoshi_core::Category, ContentType, Option<atoshi_core::Activity>, Option<&str>, atoshi_core::Intent)] = &[
            ("Antigravity", "Antigravity", Some("decision.rs — atoshi"), None, 3600, 2700, 420, atoshi_core::Category::Work, ContentType::Code, Some(atoshi_core::Activity::Coding), Some("/Computers & Electronics/Programming"), atoshi_core::Intent::Writing),
            ("com.googlecode.iterm2", "iTerm2", Some("cargo test --workspace (94 passed)"), None, 7200, 1450, 185, atoshi_core::Category::Work, ContentType::Code, Some(atoshi_core::Activity::Coding), Some("/Computers & Electronics/Programming"), atoshi_core::Intent::Debugging),
            ("com.brave.Browser", "Brave", Some("XChaCha20Poly1305 in chacha20poly1305 - Rust"), Some("https://docs.rs/chacha20poly1305/latest/"), 10800, 920, 12, atoshi_core::Category::Reference, ContentType::Docs, Some(atoshi_core::Activity::Reading), Some("/Computers & Electronics/Enterprise Technology"), atoshi_core::Intent::DocsLookup),
            ("com.brave.Browser", "Brave", Some("Calibrated System-One Decision Models via Single-Pass Logits"), Some("https://arxiv.org/html/2505.01920"), 18000, 1980, 4, atoshi_core::Category::Learning, ContentType::Article, Some(atoshi_core::Activity::Reading), Some("/Science/Computer Science"), atoshi_core::Intent::DeepReading),
            ("com.brave.Browser", "Brave", Some("Distil Labs — Task-Specific Small Language Models"), Some("https://app.distillabs.ai/slms"), 24000, 1120, 38, atoshi_core::Category::AI, ContentType::Other, None, Some("/Science/Computer Science"), atoshi_core::Intent::Research),
            ("com.brave.Browser", "Brave", Some("Arrival (2016) & Blade Runner 2049 • Letterboxd"), Some("https://letterboxd.com/film/arrival-2016/"), 42000, 840, 6, atoshi_core::Category::Entertainment, ContentType::Article, Some(atoshi_core::Activity::Reading), Some("/Arts & Entertainment/Movies/Science Fiction & Fantasy Films"), atoshi_core::Intent::DeepReading),
            ("com.spotify.client", "Spotify", Some("Nils Frahm — All Melody (Modular Synth)"), None, 48000, 1600, 2, atoshi_core::Category::Entertainment, ContentType::Other, None, Some("/Arts & Entertainment/Music & Audio/Dance & Electronic Music"), atoshi_core::Intent::DeepReading),
            ("md.obsidian", "Obsidian", Some("ADR 0003 — Zero-Retention Privacy Invariants"), None, 64000, 1520, 390, atoshi_core::Category::Work, ContentType::Docs, Some(atoshi_core::Activity::Writing), Some("/Computers & Electronics/Programming"), atoshi_core::Intent::Writing),
            ("com.brave.Browser", "Brave", Some("PR #14: Non-blocking Episode sealer & peer verification"), Some("https://github.com/abrarfahim19/atoshi/pull/1"), 82000, 780, 16, atoshi_core::Category::Work, ContentType::Code, Some(atoshi_core::Activity::Coding), Some("/Computers & Electronics/Programming"), atoshi_core::Intent::CodeReview),
        ];

        for (app_id, app_name, title, url, ago, dur, keys, cat, ct, act, topic, intent) in samples {
            let start = now - std::time::Duration::from_secs(*ago);
            let end = start + std::time::Duration::from_secs(*dur);
            let ep = atoshi_core::Episode {
                start,
                end,
                kind: atoshi_core::EpisodeKind::Active(atoshi_core::Place {
                    app_id: (*app_id).into(),
                    app_name: (*app_name).into(),
                    title: title.map(String::from),
                    url: url.map(String::from),
                }),
                continued: false,
                metrics: atoshi_core::Metrics {
                    attended: std::time::Duration::from_secs(*dur),
                    keys: *keys,
                    clicks: 9,
                    scrolls: 32,
                    words: 1800,
                    max_scroll_pct: 84,
                },
            };
            store
                .append(&atoshi_core::Record {
                    episode: ep,
                    label: atoshi_core::Label { category: *cat, content_type: *ct, activity: *act },
                    topic: topic.map(String::from),
                    intent: Some(*intent),
                    source: atoshi_core::Source::Live,
                })
                .map_err(|e| e.to_string())?;
        }

        let x_posts = vec![
            atoshi_core::x::XPost {
                author: Some("karpathy".into()),
                format: "thread".into(),
                topic: Some("/Science/Computer Science".into()),
                seen: std::time::Duration::from_secs(18),
                viewable: true,
                actions: vec!["bookmark".into(), "like".into()],
            },
            atoshi_core::x::XPost {
                author: Some("rustlang".into()),
                format: "code".into(),
                topic: Some("/Computers & Electronics/Programming".into()),
                seen: std::time::Duration::from_secs(14),
                viewable: true,
                actions: vec!["like".into()],
            },
            atoshi_core::x::XPost {
                author: Some("A24".into()),
                format: "video".into(),
                topic: Some("/Arts & Entertainment/Movies/Science Fiction & Fantasy Films".into()),
                seen: std::time::Duration::from_secs(22),
                viewable: true,
                actions: vec!["repost".into()],
            },
        ];
        x_log
            .append(&atoshi_core::x::XBatch {
                at: now - std::time::Duration::from_secs(5400),
                hour: 21,
                surface: "for_you".into(),
                posts: x_posts,
            })
            .map_err(|e| e.to_string())?;

        for (ago, agent, what, purpose, ok) in [
            (7200u64, "/usr/local/bin/claude", "ask", "Rank evening film picks for a 2h break", true),
            (3600u64, "/opt/homebrew/bin/gemini", "read:habits:coarse", "Schedule deep coding blocks", true),
            (1200u64, "/Applications/UnknownBot.app/Contents/MacOS/bot", "read:taste:detailed", "Ad targeting profile", false),
        ] {
            ledger
                .append(&atoshi_core::ledger::Entry {
                    at: now - std::time::Duration::from_secs(ago),
                    agent: agent.into(),
                    what: what.into(),
                    purpose: purpose.into(),
                    answer: ok.then(|| json!({"status": "granted"})),
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            println!("Seeded demo Twin in {}", paths::data_dir().display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("atoshi seed-demo: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atoshi_core::episode::{Episode, EpisodeKind, Metrics, Place};
    use atoshi_core::labels::{Activity, Category, Intent, Label};
    use atoshi_core::store::{Record, Source};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn infers_favorite_movie_and_custom_choices_from_twin() {
        let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let rec = Record {
            episode: Episode {
                start: now - Duration::from_secs(1800),
                end: now - Duration::from_secs(300),
                kind: EpisodeKind::Active(Place {
                    app_id: "Antigravity".into(),
                    app_name: "Antigravity".into(),
                    title: Some("decision.rs — hackBerlin".into()),
                    url: None,
                }),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(1500), keys: 320, ..Metrics::default() },
            },
            label: Label { category: Category::Work, content_type: ContentType::Code, activity: Some(Activity::Coding) },
            topic: Some("/Computers & Electronics/Programming".into()),
            intent: Some(Intent::Writing),
            source: Source::Live,
        };
        let twin = Twin::build(&[rec], now, View::Now);
        let mirror = Mirror::build(&[], now, View::Now);

        let movie = infer(&twin, &mirror, "What is my favorite movie tonight?", &[]);
        assert_eq!(movie["domain"], "Cinema & Film Inference");
        assert!(movie["ranking"].as_array().unwrap().len() >= 4);
        assert!(movie["why"].as_str().unwrap().contains("Work"));

        let custom = infer(&twin, &mirror, "Pick one: Arrival, Reality TV Reunion, Toddler Cartoon", &[]);
        assert_eq!(custom["domain"], "Direct Comparison");
        assert_eq!(custom["ranking"].as_array().unwrap().len(), 3);
    }
}
