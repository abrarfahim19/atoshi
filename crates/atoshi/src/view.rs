//! The dashboard page: `ui/index.html` with built-in themes and a snapshot of
//! the Twin, X Mirror, Settings, Ask Twin digest, and Ledger filled in.
//! Local only: sites and authors never leave this machine.

use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use atoshi_core::insights::TwinDigest;
use atoshi_core::ledger::{Entry, Ledger};
use atoshi_core::twin::{Node, Twin, View};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::{Category, ContentType, Record, TrackingSettings};
use serde_json::{Value, json};

use crate::{backends, cloud_chat, data, key, paths, show, two_factor, ui_api};

const PAGE: &str = include_str!("../../../ui/index.html");
const DEFAULT_THEME: &str = include_str!("../../../ui/themes/default.css");
const CYBERPUNK_THEME: &str = include_str!("../../../ui/themes/cyberpunk.css");
const NORD_THEME: &str = include_str!("../../../ui/themes/nord.css");
const TERMINAL_THEME: &str = include_str!("../../../ui/themes/terminal.css");

/// `atoshi theme [list | default | cyberpunk | nord | terminal | <file.css>]`: switches or lists dashboard CSS themes.
pub fn theme_cmd(args: &[String]) -> ExitCode {
    let target = paths::data_dir().join("theme.css");
    match args.first().map(String::as_str) {
        None | Some("list" | "status") => {
            let active = detect_active_theme(&target);
            println!("Active theme: {active}");
            println!("Built-in:     default, cyberpunk, nord, terminal");
            println!("Custom file:  {}", target.display());
            ExitCode::SUCCESS
        }
        Some("default" | "calm") => {
            let _ = std::fs::remove_file(&target);
            println!("Switched dashboard theme to default.");
            ExitCode::SUCCESS
        }
        Some("cyberpunk") => write_theme(&target, CYBERPUNK_THEME, "cyberpunk"),
        Some("nord") => write_theme(&target, NORD_THEME, "nord"),
        Some("terminal") => write_theme(&target, TERMINAL_THEME, "terminal"),
        Some(custom_path) => match std::fs::read_to_string(custom_path) {
            Ok(css) => write_theme(&target, &css, custom_path),
            Err(err) => {
                eprintln!("atoshi theme: cannot read `{custom_path}`: {err}");
                ExitCode::FAILURE
            }
        },
    }
}

fn detect_active_theme(target: &std::path::Path) -> &'static str {
    if !target.exists() {
        return "default";
    }
    let Ok(css) = std::fs::read_to_string(target) else { return "default" };
    if css.contains("Cyberpunk HUD") {
        "cyberpunk"
    } else if css.contains("Nord Frost") {
        "nord"
    } else if css.contains("Phosphor Terminal") {
        "terminal"
    } else {
        "custom (theme.css)"
    }
}

fn write_theme(target: &std::path::Path, css: &str, label: &str) -> ExitCode {
    if let Some(parent) = target.parent()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        eprintln!("atoshi theme: {err}");
        return ExitCode::FAILURE;
    }
    match std::fs::write(target, css) {
        Ok(()) => {
            println!("Switched dashboard theme to {label} ({}).", target.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("atoshi theme: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Current dashboard JSON state (`window.ATOSHI` payload), used both for initial
/// HTML rendering and live `/api/state` & `/api/settings` updates.
pub fn current_data_json() -> Result<Value, String> {
    let key = key::store_key().map_err(|e| e.to_string())?;
    let all_records = data::load_enriched_records().map_err(|e| format!("store: {e}"))?;
    let all_batches = XLog::open(paths::data_dir().join("x"), &key).and_then(|log| log.read_all()).unwrap_or_default();
    let ledger = Ledger::open(paths::data_dir().join("ledger.sealed"), &key).map(|(_, entries)| entries).unwrap_or_default();
    let settings = data::tracking_settings();
    Ok(build_data_json(&all_records, &all_batches, &ledger, &settings, SystemTime::now()))
}

/// The page for the current state of this machine's Twin.
pub fn current_page() -> Result<String, String> {
    let data = current_data_json()?;
    // A theme.css in the data folder replaces the default theme.
    let theme = std::fs::read_to_string(paths::data_dir().join("theme.css")).unwrap_or_else(|_| DEFAULT_THEME.to_string());
    Ok(render_page_html(&data, &theme))
}

#[cfg(test)]
pub fn page(records: &[Record], batches: &[atoshi_core::x::XBatch], ledger: &[Entry], theme: &str, now: SystemTime) -> String {
    let settings = TrackingSettings::default();
    let data = build_data_json(records, batches, ledger, &settings, now);
    render_page_html(&data, theme)
}

fn render_page_html(data: &Value, theme: &str) -> String {
    // `</` inside JSON could end the script element early.
    let serialized = data.to_string().replace("</", "<\\/");
    PAGE.replacen("/*ATOSHI_THEME*/", theme, 1)
        .replacen("/*ATOSHI_DATA*/", &format!("window.ATOSHI = {serialized};"), 1)
}

fn build_data_json(
    all_records: &[Record],
    all_batches: &[atoshi_core::x::XBatch],
    ledger: &[Entry],
    settings: &TrackingSettings,
    now: SystemTime,
) -> Value {
    let records = settings.filter_records(all_records);
    let empty_batches = Vec::new();
    let batches: &[atoshi_core::x::XBatch] = if settings.is_category_enabled(Category::Social) {
        all_batches
    } else {
        &empty_batches
    };

    let twin_view = |view| twin_json(&Twin::build(&records, now, view));
    let mirror_view = |view| {
        let mirror = Mirror::build(batches, now, view);
        if mirror.viewable_posts > 0.0 { mirror_json(&mirror) } else { Value::Null }
    };
    // One tree per Content Type, for the filter ("show only feeds").
    let mut filters = serde_json::Map::new();
    for content_type in ContentType::ALL {
        let only: Vec<Record> = records.iter().filter(|r| r.label.content_type == *content_type).cloned().collect();
        if only.iter().any(|r| matches!(r.episode.kind, atoshi_core::EpisodeKind::Active(_))) {
            let tree = |view| twin_json(&Twin::build(&only, now, view))["tree"].clone();
            filters.insert(content_type.name().to_string(), json!({ "now": tree(View::Now), "long": tree(View::LongTerm) }));
        }
    }
    let digest_now = TwinDigest::build(&records, batches, now, View::Now, &show::local_hour);
    let digest_long = TwinDigest::build(&records, batches, now, View::LongTerm, &show::local_hour);
    let (_, backend_label) = backends::active_backend(None);
    let provider_cfg = cloud_chat::load_config();
    let two_factor_cfg = two_factor::load_config();
    json!({
        "backend": backend_label,
        "provider": provider_cfg.safe_ui_json(&backend_label),
        "two_factor": two_factor_cfg.safe_ui_json(),
        "api": ui_api::endpoint_json(),
        "settings": settings.dashboard_json(all_records),
        "digest": {
            "now": digest_now.summary_json(),
            "long": digest_long.summary_json(),
        },
        "views": { "now": twin_view(View::Now), "long": twin_view(View::LongTerm) },
        "filters": filters,
        "mirror": { "now": mirror_view(View::Now), "long": mirror_view(View::LongTerm) },
        "ledger": ledger.iter().rev().take(50).map(|entry| json!({
            "time": show::clock(entry.at),
            "agent": entry.agent.rsplit('/').next().unwrap_or(&entry.agent),
            "what": entry.what.replace(':', " · "),
            "purpose": entry.purpose,
            "answered": entry.answer.is_some(),
        })).collect::<Vec<_>>(),
    })
}

fn twin_json(twin: &Twin) -> Value {
    let minutes = |secs: f64| (secs / 60.0).round();
    json!({
        "tree": if twin.root.children.is_empty() { Value::Null } else { node_json(&twin.root, &|w| show::short(Duration::from_secs_f64(w.max(0.0)))) },
        "categories": twin.category_shares.iter().map(|(c, s)| json!([c.name(), s])).collect::<Vec<_>>(),
        "intents": twin.intent_shares.iter().map(|(i, s)| json!([i.name(), s])).collect::<Vec<_>>(),
        "focus": {
            "median_minutes": minutes(twin.focus.median_run),
            "longest_minutes": minutes(twin.focus.longest_run),
            "breaks": twin.focus.breaks,
        },
        "checks": twin.checks.count,
    })
}

/// The Mirror's facets measure different things: time for Formats and
/// Rhythm, counts for Engagement; Topics and Authors are relative scores, so
/// they show only thickness and warmth.
fn mirror_json(mirror: &Mirror) -> Value {
    let time = |w: f64| show::short(Duration::from_secs_f64(w.max(0.0)));
    let none = |_: f64| String::new();
    let count = |w: f64| format!("{w:.0}");
    let facets: Vec<Value> = mirror
        .root
        .children
        .iter()
        .map(|facet| match facet.name.as_str() {
            "Formats" | "Rhythm" => node_json(facet, &time),
            "Engagement" => node_json(facet, &count),
            _ => node_json(facet, &none),
        })
        .collect();
    json!({
        "name": mirror.root.name,
        "weight": mirror.root.weight,
        "confidence": mirror.root.confidence(),
        "label": format!("{:.0} posts", mirror.viewable_posts),
        "children": facets,
    })
}

fn node_json(node: &Node, label: &dyn Fn(f64) -> String) -> Value {
    json!({
        "name": node.name,
        "weight": node.weight,
        "confidence": node.confidence(),
        "label": label(node.weight),
        "children": node.children.iter().map(|child| node_json(child, label)).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_twin_still_makes_a_complete_page() {
        let html = page(&[], &[], &[], DEFAULT_THEME, SystemTime::now());
        assert!(html.contains("window.ATOSHI = {"));
        assert!(html.contains("--warm"));
        assert!(!html.contains("/*ATOSHI_DATA*/") && !html.contains("/*ATOSHI_THEME*/"));
    }

    #[test]
    fn a_custom_theme_replaces_the_default() {
        let html = page(&[], &[], &[], ":root { --warm: hotpink; }", SystemTime::now());
        assert!(html.contains("hotpink") && !html.contains("#532de2"));
    }
}
