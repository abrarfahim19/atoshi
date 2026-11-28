//! The label rules from `data/` (with optional runtime overrides in the data
//! folder), the Model2Vec model for Topics, and multi-Episode Intent decisions.

use std::fs;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

use atoshi_core::decision::{decide_intent, decide_unknown_category};
use atoshi_core::{Category, ContentType, Episode, EpisodeKind, Intent, Label, Labels, StaticModel, Topics};

use crate::backends::{ActiveDecider, BackendMode};
use crate::{PAUSED, paths};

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

/// Full live Episode meaning: Label (with Decision Model fallback on unknown
/// sites), Topic, and fine-grained multi-Episode `Intent`.
pub fn meaning_with_context(history: &[Episode], episode: &Episode) -> (Label, Option<String>, Option<Intent>) {
    let (mut label, topic) = meaning(episode);
    if matches!(episode.kind, EpisodeKind::Break) || label.category == Category::Private {
        return (label, topic, None);
    }
    if !PAUSED.load(Ordering::SeqCst) {
        let decider = ActiveDecider::current(None);
        if matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) {
            if label.category == Category::Unclassified
                && let Some((cat, _)) = decide_unknown_category(&decider, episode, label, decider.is_cloud())
            {
                label.category = cat;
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
    }
}
