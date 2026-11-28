//! The dashboard page: ui/index.html with the theme and a snapshot of the
//! Twin, the X Mirror and the Ledger filled in. Local only: it names sites
//! and authors, which never leave this machine.

use std::time::{Duration, SystemTime};

use atoshi_core::ledger::{Entry, Ledger};
use atoshi_core::twin::{Node, Twin, View};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::{Record, Store};
use serde_json::{Value, json};

use crate::{key, paths, show};

const PAGE: &str = include_str!("../../../ui/index.html");
const DEFAULT_THEME: &str = include_str!("../../../ui/themes/default.css");

/// The page for the current state of this machine's Twin.
pub fn current_page() -> Result<String, String> {
    let key = key::store_key().map_err(|e| e.to_string())?;
    let records = Store::open(paths::data_dir().join("episodes"), &key)
        .and_then(|store| store.read_all())
        .map_err(|e| format!("store: {e}"))?;
    let batches = XLog::open(paths::data_dir().join("x"), &key).and_then(|log| log.read_all()).unwrap_or_default();
    let ledger = Ledger::open(paths::data_dir().join("ledger.sealed"), &key).map(|(_, entries)| entries).unwrap_or_default();
    // A theme.css in the data folder replaces the default theme.
    let theme = std::fs::read_to_string(paths::data_dir().join("theme.css")).unwrap_or_else(|_| DEFAULT_THEME.to_string());
    Ok(page(&records, &batches, &ledger, &theme, SystemTime::now()))
}

pub fn page(records: &[Record], batches: &[atoshi_core::x::XBatch], ledger: &[Entry], theme: &str, now: SystemTime) -> String {
    let twin_view = |view| twin_json(&Twin::build(records, now, view));
    let mirror_view = |view| {
        let mirror = Mirror::build(batches, now, view);
        if mirror.viewable_posts > 0.0 { mirror_json(&mirror) } else { Value::Null }
    };
    // One tree per Content Type, for the filter ("show only feeds").
    let mut filters = serde_json::Map::new();
    for content_type in atoshi_core::ContentType::ALL {
        let only: Vec<Record> = records.iter().filter(|r| r.label.content_type == *content_type).cloned().collect();
        if only.iter().any(|r| matches!(r.episode.kind, atoshi_core::EpisodeKind::Active(_))) {
            let tree = |view| twin_json(&Twin::build(&only, now, view))["tree"].clone();
            filters.insert(content_type.name().to_string(), json!({ "now": tree(View::Now), "long": tree(View::LongTerm) }));
        }
    }
    let data = json!({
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
    // `</` inside JSON could end the script element early.
    let data = data.to_string().replace("</", "<\\/");
    PAGE.replacen("/*ATOSHI_THEME*/", theme, 1).replacen("/*ATOSHI_DATA*/", &format!("window.ATOSHI = {data};"), 1)
}

fn twin_json(twin: &Twin) -> Value {
    let minutes = |secs: f64| (secs / 60.0).round();
    json!({
        "tree": if twin.root.children.is_empty() { Value::Null } else { node_json(&twin.root, &|w| show::short(Duration::from_secs_f64(w.max(0.0)))) },
        "categories": twin.category_shares.iter().map(|(c, s)| json!([c.name(), s])).collect::<Vec<_>>(),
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
        assert!(html.contains("hotpink") && !html.contains("#e8590c"));
    }
}
