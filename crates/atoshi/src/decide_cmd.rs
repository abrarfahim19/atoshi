//! CLI commands to inspect/switch the Decision Model backend (`atoshi backend`)
//! and run live calibrated System-One decisions (`atoshi decide`).

use std::process::ExitCode;
use std::time::Instant;

use atoshi_core::decision::{DecisionModel, EmbeddingDecider, LETTERS};

use crate::backends::{
    self, BackendMode, active_backend, call_distil_llama, call_gemini_decision, calibration_temperature,
    configured_mode, distil_reachable, gemini_api_key, llama_url, set_mode,
};
use crate::data;

const BACKEND_USAGE: &str = "usage: atoshi backend [status | auto | distil | gemini | embed]";
const DECIDE_USAGE: &str =
    "usage: atoshi decide [--backend auto|distil|gemini|embed] --evidence <state> --question <criterion> <opt1> <opt2> [...]";

pub fn backend(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        None | Some("status") => {
            let mode = configured_mode();
            let (_, active_label) = active_backend(Some(mode));
            let url = llama_url();
            println!("Configured mode   {} ({})", mode.name(), mode.label());
            println!("Active backend    {active_label}");
            println!(
                "Distil SLM        {} ({url}, T={:.2})",
                if distil_reachable(&url) { "reachable" } else { "offline (start llama-server)" },
                calibration_temperature()
            );
            println!(
                "Gemini Decision 1 {}",
                if gemini_api_key().is_some() { "API key configured" } else { "not configured (set GEMINI_API_KEY)" }
            );
            ExitCode::SUCCESS
        }
        Some(choice) => {
            let Some(mode) = BackendMode::parse(choice) else {
                eprintln!("atoshi backend: unknown mode `{choice}`\n{BACKEND_USAGE}");
                return ExitCode::from(2);
            };
            match set_mode(mode) {
                Ok(()) => {
                    let (_, active_label) = active_backend(Some(mode));
                    println!("Decision Model set to `{}` → {active_label}", mode.name());
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("atoshi backend: {err}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

pub fn decide(args: &[String]) -> ExitCode {
    let mut override_mode: Option<BackendMode> = None;
    let mut evidence: Option<String> = None;
    let mut question: Option<String> = None;
    let mut options: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--backend" | "-b" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("{DECIDE_USAGE}");
                    return ExitCode::from(2);
                };
                let Some(mode) = BackendMode::parse(val) else {
                    eprintln!("atoshi decide: unknown backend `{val}`\n{DECIDE_USAGE}");
                    return ExitCode::from(2);
                };
                override_mode = Some(mode);
                i += 2;
            }
            "--evidence" | "-e" => {
                evidence = args.get(i + 1).cloned();
                i += 2;
            }
            "--question" | "-q" => {
                question = args.get(i + 1).cloned();
                i += 2;
            }
            "-h" | "--help" => {
                println!("{DECIDE_USAGE}");
                return ExitCode::SUCCESS;
            }
            opt => {
                options.push(opt.to_string());
                i += 1;
            }
        }
    }

    let (Some(evidence), Some(question)) = (evidence, question) else {
        eprintln!("{DECIDE_USAGE}");
        return ExitCode::from(2);
    };
    if !(2..=LETTERS.len()).contains(&options.len()) {
        eprintln!("atoshi decide: provide between 2 and {} options", LETTERS.len());
        return ExitCode::from(2);
    }

    let (resolved, label) = active_backend(override_mode);
    let refs: Vec<&str> = options.iter().map(String::as_str).collect();
    let started = Instant::now();
    let result: Result<Vec<f32>, String> = match resolved {
        BackendMode::Distil => {
            call_distil_llama(&llama_url(), calibration_temperature(), &evidence, &question, &refs)
        }
        BackendMode::Gemini => call_gemini_decision(&evidence, &question, &refs),
        BackendMode::Embed | BackendMode::Auto => {
            if let Some((model, _)) = data::topic_model() {
                Ok(EmbeddingDecider { model, temperature: 0.05 }.decide(&evidence, &question, &refs))
            } else {
                Err("Model2Vec is not installed (run scripts/fetch-model.sh or pass --backend distil|gemini)".into())
            }
        }
    };
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

    let probs = match result {
        Ok(probs) => probs,
        Err(err) => {
            eprintln!("atoshi decide ({label}): {err}");
            return ExitCode::FAILURE;
        }
    };

    let mut ranked: Vec<(usize, f32)> = probs.into_iter().enumerate().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    println!("Backend    {label} ({elapsed_ms:.0} ms)");
    println!("Criterion  {question}\n");
    for (idx, p) in ranked {
        let filled = (p.clamp(0.0, 1.0) * 10.0).round() as usize;
        let bar = format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled));
        println!("  {}  {:>5.1}%  {bar}  {}", LETTERS[idx], p * 100.0, options[idx]);
    }
    let _ = backends::DEFAULT_LLAMA_URL;
    ExitCode::SUCCESS
}
