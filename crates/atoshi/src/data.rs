//! The label rules from `data/` (with optional runtime overrides in the data
//! folder), persistent SLM-learned category cache (`learned-labels.tsv`),
//! the Model2Vec model for Topics, and multi-Episode Intent decisions.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};

use atoshi_core::decision::{decide_intent, decide_unknown_category};
use atoshi_core::labels::is_system_idle_app;
use atoshi_core::{
    Category, ContentType, Episode, EpisodeKind, Intent, Label, Labels, Record, Source, StaticModel, Store, Topics,
};

use crate::backends::{ActiveDecider, BackendMode};
use crate::{PAUSED, key, paths};

const EMBEDDED_CATEGORIES: &str = include_str!("../../../data/categories.tsv");
const EMBEDDED_URL_RULES: &str = include_str!("../../../data/url-rules.tsv");
const EMBEDDED_APPS: &str = include_str!("../../../data/apps.tsv");

fn read_data_or_default(filename: &str, embedded: &'static str) -> String {
    fs::read_to_string(paths::data_dir().join(filename)).unwrap_or_else(|_| embedded.to_string())
}

fn parse_labels_with_fallback(categories: &str, url_rules: &str, apps: &str) -> Labels {
    Labels::parse(categories, url_rules, apps).unwrap_or_else(|error| {
        eprintln!("atoshi: invalid custom TSV override ({error}); falling back to built-in rules");
        Labels::parse(EMBEDDED_CATEGORIES, EMBEDDED_URL_RULES, EMBEDDED_APPS)
            .expect("embedded data/ files are checked by atoshi-core's tests")
    })
}

pub fn labels() -> &'static Labels {
    static LABELS: OnceLock<Labels> = OnceLock::new();
    LABELS.get_or_init(|| {
        let categories = read_data_or_default("categories.tsv", EMBEDDED_CATEGORIES);
        let url_rules = read_data_or_default("url-rules.tsv", EMBEDDED_URL_RULES);
        let apps = read_data_or_default("apps.tsv", EMBEDDED_APPS);
        parse_labels_with_fallback(&categories, &url_rules, &apps)
    })
}

fn learned_cache() -> &'static Mutex<HashMap<String, Category>> {
    static LEARNED: OnceLock<Mutex<HashMap<String, Category>>> = OnceLock::new();
    LEARNED.get_or_init(|| {
        let mut map = HashMap::new();
        let file = paths::data_dir().join("learned-labels.tsv");
        if let Ok(text) = fs::read_to_string(file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let mut parts = line.split('\t');
                if let (Some(k), Some(cat_str)) = (parts.next(), parts.next())
                    && let Ok(cat) = cat_str.trim().parse::<Category>()
                {
                    map.insert(k.trim().to_ascii_lowercase(), cat);
                }
            }
        }
        Mutex::new(map)
    })
}

/// Canonical cache key (`domain:<host>` or `app:<name>`) for an Episode's Place.
pub fn place_cache_key(kind: &EpisodeKind) -> Option<String> {
    let EpisodeKind::Active(place) = kind else { return None };
    if is_system_idle_app(&place.app_id, &place.app_name) {
        return None;
    }
    if let Some(url) = &place.url {
        let rest = url.split_once("://")?.1;
        let host = rest
            .split(['/', '?', '#'])
            .next()?
            .rsplit('@')
            .next()?
            .split(':')
            .next()?
            .to_ascii_lowercase();
        let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(&host);
        if host.is_empty() || host == "localhost" || host == "127.0.0.1" {
            return None;
        }
        Some(format!("domain:{host}"))
    } else {
        let key = if !place.app_id.is_empty() && !place.app_id.starts_with("pid:") {
            place.app_id.to_ascii_lowercase()
        } else {
            place.app_name.to_ascii_lowercase()
        };
        (!key.is_empty()).then(|| format!("app:{key}"))
    }
}

pub fn lookup_learned(kind: &EpisodeKind) -> Option<Category> {
    let key = place_cache_key(kind)?;
    let guard = learned_cache().lock().ok()?;
    if let Some(&cat) = guard.get(&key) {
        return Some(cat);
    }
    if let Some(mut host) = key.strip_prefix("domain:") {
        while let Some((_, parent)) = host.split_once('.') {
            if !parent.contains('.') {
                break;
            }
            if let Some(&cat) = guard.get(&format!("domain:{parent}")) {
                return Some(cat);
            }
            host = parent;
        }
    }
    None
}

pub fn record_learned(kind: &EpisodeKind, category: Category) {
    if matches!(category, Category::Unclassified | Category::Private) {
        return;
    }
    let Some(key) = place_cache_key(kind) else { return };
    let Ok(mut guard) = learned_cache().lock() else { return };
    if guard.get(&key) == Some(&category) {
        return;
    }
    guard.insert(key.clone(), category);
    drop(guard);
    let dir = paths::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("learned-labels.tsv")) {
        let _ = writeln!(f, "{key}\t{}", category.name());
    }
}

/// Re-evaluates `Unclassified` historical Records in memory against current `data/*.tsv`
/// rules and `learned-labels.tsv` without altering sealed files on disk.
pub fn enrich_records(records: &mut [Record]) {
    let rules = labels();
    for record in records.iter_mut() {
        if record.label.category != Category::Unclassified {
            continue;
        }
        let refreshed = rules.label(&record.episode.kind);
        let resolved_cat = if refreshed.category != Category::Unclassified {
            Some(refreshed.category)
        } else {
            lookup_learned(&record.episode.kind)
        };
        if let Some(cat) = resolved_cat {
            record.label.category = cat;
            if refreshed.content_type != ContentType::Other {
                record.label.content_type = refreshed.content_type;
            }
            if record.label.activity.is_none() {
                record.label.activity = refreshed.activity;
            }
            if record.source == Source::Live {
                record.intent = Intent::heuristic(
                    record.label,
                    record.episode.metrics.keys,
                    record.episode.metrics.attended.as_secs(),
                    record.episode.metrics.max_scroll_pct,
                );
            }
        }
    }
}

/// Opens the sealed Episode store, reads all Records, and applies live rule + learned-label enrichment.
pub fn load_enriched_records() -> Result<Vec<Record>, String> {
    let k = key::store_key().map_err(|e| e.to_string())?;
    let mut records = Store::open(paths::data_dir().join("episodes"), &k)
        .and_then(|s| s.read_all())
        .map_err(|e| e.to_string())?;
    enrich_records(&mut records);
    Ok(records)
}

/// The Topic model, or `None` (with one hint) when the model files are missing.
pub fn topic_model() -> Option<&'static (StaticModel, Topics)> {
    static MODEL: OnceLock<Option<(StaticModel, Topics)>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let dir = paths::data_dir().join("models/potion-base-8M");
            let model = StaticModel::load(&dir)
                .map_err(|error| eprintln!("atoshi: Topics are off until scripts/fetch-model.sh has run ({error})"))
                .ok()?;
            let topics_tsv = read_data_or_default("topics.tsv", include_str!("../../../data/topics.tsv"));
            let topics = Topics::new(&topics_tsv, &model)
                .map_err(|error| eprintln!("atoshi: {error}"))
                .ok()?;
            Some((model, topics))
        })
        .as_ref()
}

/// Basic Label + Topic meaning for single-Episode lookups and Backfill.
pub fn meaning(episode: &Episode) -> (Label, Option<String>) {
    let mut label = labels().label(&episode.kind);
    if label.category == Category::Unclassified
        && let Some(learned) = lookup_learned(&episode.kind)
    {
        label.category = learned;
    }
    let EpisodeKind::Active(place) = &episode.kind else { return (label, None) };
    let (Some(_), Some(title)) = (&place.url, &place.title) else { return (label, None) };
    if label.content_type == ContentType::Feed {
        return (label, None);
    }
    let Some(guess) = topic_model().and_then(|(model, topics)| topics.guess(model, title)) else {
        return (label, None);
    };
    if guess.topic.private {
        label.category = Category::Private;
        return (label, None);
    }
    (label, Some(guess.topic.path.clone()))
}

/// Full live Episode meaning: Label (with Decision Model fallback + auto-cache on
/// unknown apps/sites), Topic, and fine-grained multi-Episode `Intent`.
pub fn meaning_with_context(history: &[Episode], episode: &Episode) -> (Label, Option<String>, Option<Intent>) {
    let (mut label, topic) = meaning(episode);
    if matches!(episode.kind, EpisodeKind::Break) || label.category == Category::Private {
        return (label, topic, None);
    }
    if let EpisodeKind::Active(p) = &episode.kind
        && is_system_idle_app(&p.app_id, &p.app_name)
    {
        return (label, topic, None);
    }
    if !PAUSED.load(Ordering::SeqCst) {
        let decider = ActiveDecider::current(None);
        if matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) {
            if label.category == Category::Unclassified
                && let Some((cat, prob)) = decide_unknown_category(&decider, episode, label, decider.is_cloud())
            {
                label.category = cat;
                if prob >= 0.45 {
                    record_learned(&episode.kind, cat);
                }
            }
            let intent = decide_intent(&decider, history, episode, label, decider.is_cloud()).map(|(i, _)| i).or_else(|| {
                Intent::heuristic(
                    label,
                    episode.metrics.keys,
                    episode.metrics.attended.as_secs(),
                    episode.metrics.max_scroll_pct,
                )
            });
            return (label, topic, intent);
        }
    }
    let intent = Intent::heuristic(
        label,
        episode.metrics.keys,
        episode.metrics.attended.as_secs(),
        episode.metrics.max_scroll_pct,
    );
    (label, topic, intent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_custom_tsv_falls_back_to_embedded_rules_without_panicking() {
        let recovered = parse_labels_with_fallback("malformed_no_tab_column", EMBEDDED_URL_RULES, EMBEDDED_APPS);
        assert_eq!(recovered.category("github.com"), Category::Work);
        assert_eq!(recovered.category("distillabs.ai"), Category::AI);
    }
}
