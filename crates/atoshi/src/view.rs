//! The dashboard page: `ui/index.html` with built-in themes, live TwinOracle
//! connection metadata, and a snapshot of the Twin, X Mirror, and Ledger.
//! Local only: sites and authors never leave this machine.

use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use atoshi_core::ledger::{Entry, Ledger};
use atoshi_core::twin::{Node, Twin, View};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::{Category, ContentType, Record};
use serde_json::{Value, json};

use crate::{backends, data, key, paths, show};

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
        "custom"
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

/// The page for the current state of this machine's Twin.
pub fn current_page() -> Result<String, String> {
    current_page_with_oracle(None)
}

/// The page for the current state of this machine's Twin, optionally wired to a live loopback Oracle.
pub fn current_page_with_oracle(oracle: Option<(&str, &str)>) -> Result<String, String> {
    let key = key::store_key().map_err(|e| e.to_string())?;
    let records = data::load_enriched_records().map_err(|e| format!("store: {e}"))?;
    let batches = XLog::open(paths::data_dir().join("x"), &key).and_then(|log| log.read_all()).unwrap_or_default();
    let ledger = Ledger::open(paths::data_dir().join("ledger.sealed"), &key).map(|(_, entries)| entries).unwrap_or_default();
    let theme_path = paths::data_dir().join("theme.css");
    let theme = std::fs::read_to_string(&theme_path).unwrap_or_else(|_| DEFAULT_THEME.to_string());
    let active_theme = detect_active_theme(&theme_path);
    Ok(page_with_meta(&records, &batches, &ledger, &theme, active_theme, oracle, SystemTime::now()))
}

#[cfg(test)]
pub fn page(records: &[Record], batches: &[atoshi_core::x::XBatch], ledger: &[Entry], theme: &str, now: SystemTime) -> String {
    page_with_meta(records, batches, ledger, theme, "default", None, now)
}

fn page_with_meta(
    records: &[Record],
    batches: &[atoshi_core::x::XBatch],
    ledger: &[Entry],
    theme: &str,
    active_theme: &str,
    oracle: Option<(&str, &str)>,
    now: SystemTime,
) -> String {
    let twin_view = |view| twin_json(&Twin::build(records, now, view));
    let mirror_view = |view| {
        let mirror = Mirror::build(batches, now, view);
        if mirror.viewable_posts > 0.0 { mirror_json(&mirror) } else { Value::Null }
    };
    let mut filters = serde_json::Map::new();
    for content_type in ContentType::ALL {
        let only: Vec<Record> = records.iter().filter(|r| r.label.content_type == *content_type).cloned().collect();
        if only.iter().any(|r| matches!(r.episode.kind, atoshi_core::EpisodeKind::Active(_))) {
            let tree = |view| twin_json(&Twin::build(&only, now, view))["tree"].clone();
            filters.insert(content_type.name().to_string(), json!({ "now": tree(View::Now), "long": tree(View::LongTerm) }));
        }
    }
    let (_, backend_label) = backends::active_backend(None);
    let is_builtin = [DEFAULT_THEME, CYBERPUNK_THEME, NORD_THEME, TERMINAL_THEME].contains(&theme);
    let themes_json = if is_builtin {
        json!({
            "default": DEFAULT_THEME,
            "cyberpunk": CYBERPUNK_THEME,
            "nord": NORD_THEME,
            "terminal": TERMINAL_THEME,
        })
    } else {
        json!({ "custom": theme })
    };
    let effective_theme = if is_builtin { active_theme } else { "custom" };
    let data = json!({
        "backend": backend_label,
        "active_theme": effective_theme,
        "themes": themes_json,
        "oracle": oracle.map(|(url, tok)| json!({"url": url, "token": tok})).unwrap_or(Value::Null),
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
    });
    let data = data.to_string().replace("</", "<\\/");
    PAGE.replacen("/*ATOSHI_THEME*/", theme, 1).replacen("/*ATOSHI_DATA*/", &format!("window.ATOSHI = {data};"), 1)
}

fn twin_json(twin: &Twin) -> Value {
    let minutes = |secs: f64| (secs / 60.0).round();
    let unclass_share: f64 = twin
        .category_shares
        .iter()
        .find(|(c, _)| *c == Category::Unclassified)
        .map(|(_, s)| *s)
        .unwrap_or(0.0);
    let classified_pct = if twin.root.weight > 0.0 {
        ((1.0 - unclass_share).clamp(0.0, 1.0) * 100.0).round()
    } else {
        100.0
    };
    let mut topics = Vec::new();
    for cat in &twin.root.children {
        if cat.name == Category::Private.name() {
            continue;
        }
        for topic in cat.children.iter().filter(|t| t.name != "Other") {
            let share = if twin.root.weight > 0.0 { topic.weight / twin.root.weight } else { 0.0 };
            topics.push((topic.name.clone(), share));
        }
    }
    topics.sort_by(|a, b| b.1.total_cmp(&a.1));

    json!({
        "total_label": show::short(Duration::from_secs_f64(twin.root.weight.max(0.0))),
        "total_seconds": twin.root.weight.round(),
        "classified_pct": classified_pct,
        "tree": if twin.root.children.is_empty() { Value::Null } else { node_json(&twin.root, &|w| show::short(Duration::from_secs_f64(w.max(0.0)))) },
        "categories": twin.category_shares.iter().filter(|(c, _)| *c != Category::Private).map(|(c, s)| json!([c.name(), s])).collect::<Vec<_>>(),
        "topics": topics.into_iter().take(8).map(|(n, s)| json!([n, s])).collect::<Vec<_>>(),
        "formats": twin.content_type_shares.iter().filter(|(ct, _)| *ct != ContentType::Other).map(|(ct, s)| json!([ct.name(), s])).collect::<Vec<_>>(),
        "intents": twin.intent_shares.iter().map(|(i, s)| json!([i.name(), s])).collect::<Vec<_>>(),
        "focus": {
            "median_minutes": minutes(twin.focus.median_run),
            "longest_minutes": minutes(twin.focus.longest_run),
            "breaks": twin.focus.breaks,
        },
        "checks": twin.checks.count,
    })
}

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
        assert!(html.contains("hotpink") && !html.contains("#e8590c"));
    }
}
