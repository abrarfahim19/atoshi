//! User-controlled Class Filter (`tracking.json`): toggles which Categories,
//! Task Intents, and Activities Atoshi records and includes in the Twin.
//! Terms follow GLOSSARY.md.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use serde_json::{Value, json};

use crate::episode::EpisodeKind;
use crate::labels::{Activity, Category, Intent, Label};
use crate::store::{Record, Source};

const BACKFILL_VISIT_SECS: f64 = 30.0;

/// Which classification buckets the user has muted from tracking and analysis.
/// Empty sets mean every class is tracked (the default).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackingSettings {
    pub disabled_categories: BTreeSet<Category>,
    pub disabled_intents: BTreeSet<Intent>,
    pub disabled_activities: BTreeSet<Activity>,
}

impl TrackingSettings {
    pub fn is_category_enabled(&self, category: Category) -> bool {
        !self.disabled_categories.contains(&category)
    }

    pub fn is_intent_enabled(&self, intent: Intent) -> bool {
        !self.disabled_intents.contains(&intent)
    }

    pub fn is_activity_enabled(&self, activity: Activity) -> bool {
        !self.disabled_activities.contains(&activity)
    }

    pub fn set_category(&mut self, category: Category, enabled: bool) {
        if enabled {
            self.disabled_categories.remove(&category);
        } else {
            self.disabled_categories.insert(category);
        }
    }

    pub fn set_intent(&mut self, intent: Intent, enabled: bool) {
        if enabled {
            self.disabled_intents.remove(&intent);
        } else {
            self.disabled_intents.insert(intent);
        }
    }

    pub fn set_activity(&mut self, activity: Activity, enabled: bool) {
        if enabled {
            self.disabled_activities.remove(&activity);
        } else {
            self.disabled_activities.insert(activity);
        }
    }

    /// Toggles a single named class across Category, Intent, or Activity (`kind` optional).
    pub fn set_by_name(&mut self, kind: Option<&str>, name: &str, enabled: bool) -> Result<(), String> {
        match kind.map(|k| k.trim().to_ascii_lowercase()).as_deref() {
            Some("category") => {
                let c = Category::from_str(name)?;
                self.set_category(c, enabled);
                Ok(())
            }
            Some("intent") => {
                let i = Intent::from_str(name)?;
                self.set_intent(i, enabled);
                Ok(())
            }
            Some("activity") => {
                let a = Activity::from_str(name)?;
                self.set_activity(a, enabled);
                Ok(())
            }
            None => {
                let mut matched = false;
                if let Ok(c) = Category::from_str(name) {
                    self.set_category(c, enabled);
                    matched = true;
                }
                if let Ok(i) = Intent::from_str(name) {
                    self.set_intent(i, enabled);
                    matched = true;
                }
                if let Ok(a) = Activity::from_str(name) {
                    self.set_activity(a, enabled);
                    matched = true;
                }
                if matched {
                    Ok(())
                } else {
                    Err(format!("unknown class `{name}`"))
                }
            }
            Some(other) => Err(format!("unknown class group `{other}` (expected category, intent, or activity)")),
        }
    }

    /// Applies a named quick preset (`all`, `work_focus`, `privacy_strict`).
    pub fn apply_preset(&mut self, preset: &str) -> Result<(), String> {
        match preset.trim().to_ascii_lowercase().as_str() {
            "all" | "reset" => {
                *self = Self::default();
                Ok(())
            }
            "work_focus" => {
                *self = Self::default();
                for c in [Category::Social, Category::Entertainment, Category::Shopping] {
                    self.set_category(c, false);
                }
                for i in [Intent::FeedSkimming, Intent::Shopping] {
                    self.set_intent(i, false);
                }
                self.set_activity(Activity::Scrolling, false);
                Ok(())
            }
            "privacy_strict" => {
                *self = Self::default();
                for c in [Category::Private, Category::Social, Category::Communication, Category::Unclassified] {
                    self.set_category(c, false);
                }
                self.set_activity(Activity::Messaging, false);
                Ok(())
            }
            other => Err(format!("unknown preset `{other}` (expected all, work_focus, or privacy_strict)")),
        }
    }

    /// Whether a newly closed or backfilled Episode should be tracked.
    /// Break Episodes are governed solely by `Activity::Break` rather than `Category::Unclassified`.
    pub fn allows_episode(&self, kind: &EpisodeKind, label: Label, intent: Option<Intent>) -> bool {
        if matches!(kind, EpisodeKind::Break) {
            return self.is_activity_enabled(Activity::Break);
        }
        self.is_category_enabled(label.category)
            && label.activity.is_none_or(|a| self.is_activity_enabled(a))
            && intent.is_none_or(|i| self.is_intent_enabled(i))
    }

    /// Whether a stored `Record` passes the active Class Filter.
    pub fn allows_record(&self, record: &Record) -> bool {
        self.allows_episode(&record.episode.kind, record.label, record.intent)
    }

    /// Filters a slice of stored `Record`s down to enabled classes only.
    pub fn filter_records(&self, records: &[Record]) -> Vec<Record> {
        if self.is_all_enabled() {
            return records.to_vec();
        }
        records.iter().filter(|r| self.allows_record(r)).cloned().collect()
    }

    pub fn is_all_enabled(&self) -> bool {
        self.disabled_categories.is_empty()
            && self.disabled_intents.is_empty()
            && self.disabled_activities.is_empty()
    }

    pub fn enabled_counts(&self) -> (usize, usize) {
        let total = Category::ALL.len() + Intent::ALL.len() + Activity::ALL.len();
        let disabled =
            self.disabled_categories.len() + self.disabled_intents.len() + self.disabled_activities.len();
        (total.saturating_sub(disabled), total)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "disabled_categories": self.disabled_categories.iter().map(|c| c.name()).collect::<Vec<_>>(),
            "disabled_intents": self.disabled_intents.iter().map(|i| i.name()).collect::<Vec<_>>(),
            "disabled_activities": self.disabled_activities.iter().map(|a| a.name()).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Self {
        let parse_set = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| item.as_str().map(String::from))
                .collect()
        };
        let disabled_categories = parse_set("disabled_categories")
            .into_iter()
            .filter_map(|s| Category::from_str(&s).ok())
            .collect();
        let disabled_intents = parse_set("disabled_intents")
            .into_iter()
            .filter_map(|s| Intent::from_str(&s).ok())
            .collect();
        let disabled_activities = parse_set("disabled_activities")
            .into_iter()
            .filter_map(|s| Activity::from_str(&s).ok())
            .collect();
        Self { disabled_categories, disabled_intents, disabled_activities }
    }

    /// Rich UI representation including descriptions and raw tracked seconds per class
    /// (measured across all stored `all_records` before filtering, so users can see
    /// how much history sits behind even a currently-disabled toggle).
    pub fn dashboard_json(&self, all_records: &[Record]) -> Value {
        let mut cat_secs: BTreeMap<Category, f64> = BTreeMap::new();
        let mut int_secs: BTreeMap<Intent, f64> = BTreeMap::new();
        let mut act_secs: BTreeMap<Activity, f64> = BTreeMap::new();

        for r in all_records {
            let secs = match r.source {
                Source::Live => match &r.episode.kind {
                    EpisodeKind::Break => r.episode.duration().as_secs_f64(),
                    EpisodeKind::Active(_) => r.episode.metrics.attended.as_secs_f64(),
                },
                Source::Backfill => BACKFILL_VISIT_SECS,
            };
            if matches!(r.episode.kind, EpisodeKind::Break) {
                *act_secs.entry(Activity::Break).or_default() += secs;
                continue;
            }
            *cat_secs.entry(r.label.category).or_default() += secs;
            if let Some(i) = r.intent {
                *int_secs.entry(i).or_default() += secs;
            }
            if let Some(a) = r.label.activity {
                *act_secs.entry(a).or_default() += secs;
            }
        }

        let (enabled, total) = self.enabled_counts();
        json!({
            "enabled_count": enabled,
            "total_count": total,
            "categories": Category::ALL.iter().map(|&c| json!({
                "name": c.name(),
                "description": category_description(c),
                "enabled": self.is_category_enabled(c),
                "seconds": cat_secs.get(&c).copied().unwrap_or(0.0).round() as u64,
            })).collect::<Vec<_>>(),
            "intents": Intent::ALL.iter().map(|&i| json!({
                "name": i.name(),
                "description": intent_short_description(i),
                "enabled": self.is_intent_enabled(i),
                "seconds": int_secs.get(&i).copied().unwrap_or(0.0).round() as u64,
            })).collect::<Vec<_>>(),
            "activities": Activity::ALL.iter().map(|&a| json!({
                "name": a.name(),
                "description": activity_description(a),
                "enabled": self.is_activity_enabled(a),
                "seconds": act_secs.get(&a).copied().unwrap_or(0.0).round() as u64,
            })).collect::<Vec<_>>(),
        })
    }
}

pub fn category_description(c: Category) -> &'static str {
    match c {
        Category::Work => "IDEs, terminals, repositories, cloud consoles & productivity tools",
        Category::Learning => "Courses, lectures, papers, tutorials & study resources",
        Category::Reference => "API docs, manuals, wikis & technical specifications",
        Category::AI => "AI coding tools, chat assistants, model playgrounds & ML platforms",
        Category::News => "Journalism, tech/world news articles & newsletters",
        Category::Social => "X, Reddit, Hacker News, forums & social timelines",
        Category::Communication => "Messaging apps, email, Slack, Discord & team chat",
        Category::Entertainment => "Video streaming, music, gaming, sports & leisure media",
        Category::Shopping => "Online stores, product pages, reviews & marketplaces",
        Category::Search => "Web, code & video search queries",
        Category::Private => "Sensitive topics (health, politics, dating) kept off-limits to Agents",
        Category::Unclassified => "Uncategorized native apps, localhost ports & unknown domains",
    }
}

pub fn intent_short_description(i: Intent) -> &'static str {
    match i {
        Intent::Debugging => "Investigating errors, test/build failures, crashes & fixes",
        Intent::CodeReview => "Inspecting pull requests, diffs, commits & issues",
        Intent::DocsLookup => "Consulting API/SDK reference docs during implementation",
        Intent::DeepReading => "Sustained reading or full-lecture study (>=3m or >=85% read)",
        Intent::Writing => "Active coding, drafting prose, notes or messages with sustained typing",
        Intent::Research => "Multi-source search queries, forum threads & exploration",
        Intent::Shopping => "Comparing products, pricing & purchase options",
        Intent::FeedSkimming => "Passive timeline scrolling & short-clip browsing",
    }
}

pub fn activity_description(a: Activity) -> &'static str {
    match a {
        Activity::Coding => "Editing code, running terminal builds & repository work",
        Activity::Writing => "Authoring notes, documents & structured text",
        Activity::Reading => "Reading articles, documentation & discussion threads",
        Activity::Watching => "Watching videos, talks & streams",
        Activity::Scrolling => "Skimming feeds & short-form timelines",
        Activity::Messaging => "Direct chat, email & team communication",
        Activity::Searching => "Running search engine lookups",
        Activity::Break => "Stepping away for 3+ minutes with nothing playing",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episode::{Episode, Metrics, Place};
    use crate::labels::ContentType;
    use std::time::{Duration, UNIX_EPOCH};

    fn sample_record(cat: Category, act: Option<Activity>, intent: Option<Intent>, is_break: bool) -> Record {
        let kind = if is_break {
            EpisodeKind::Break
        } else {
            EpisodeKind::Active(Place {
                app_id: "com.brave.Browser".into(),
                app_name: "Brave".into(),
                title: Some("Title".into()),
                url: Some("https://example.com".into()),
            })
        };
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(1_000),
                end: UNIX_EPOCH + Duration::from_secs(1_120),
                kind,
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(120), ..Metrics::default() },
            },
            label: Label { category: cat, content_type: ContentType::Other, activity: act },
            topic: None,
            intent,
            source: Source::Live,
        }
    }

    #[test]
    fn default_settings_track_every_class_and_round_trip_json() {
        let mut settings = TrackingSettings::default();
        assert!(settings.is_all_enabled());
        settings.set_category(Category::Shopping, false);
        settings.set_intent(Intent::FeedSkimming, false);
        settings.set_activity(Activity::Messaging, false);

        let restored = TrackingSettings::from_json(&settings.to_json());
        assert_eq!(restored, settings);
        assert!(!restored.is_category_enabled(Category::Shopping));
        assert!(!restored.is_intent_enabled(Intent::FeedSkimming));
        assert!(!restored.is_activity_enabled(Activity::Messaging));
        assert!(restored.is_category_enabled(Category::Work));
    }

    #[test]
    fn disabling_unclassified_keeps_breaks_until_break_activity_is_disabled() {
        let mut settings = TrackingSettings::default();
        settings.set_category(Category::Unclassified, false);

        let unknown_site = sample_record(Category::Unclassified, None, Some(Intent::Research), false);
        let brk = sample_record(Category::Unclassified, Some(Activity::Break), None, true);

        assert!(!settings.allows_record(&unknown_site));
        assert!(settings.allows_record(&brk), "Break must stay tracked unless Activity::Break is disabled");

        settings.set_activity(Activity::Break, false);
        assert!(!settings.allows_record(&brk));
    }

    #[test]
    fn presets_and_named_toggles_filter_records_cleanly() {
        let records = vec![
            sample_record(Category::Work, Some(Activity::Coding), Some(Intent::Debugging), false),
            sample_record(Category::Social, Some(Activity::Scrolling), Some(Intent::FeedSkimming), false),
        ];
        let mut settings = TrackingSettings::default();
        settings.apply_preset("work_focus").unwrap();
        let kept = settings.filter_records(&records);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].label.category, Category::Work);

        settings.set_by_name(Some("intent"), "Debugging", false).unwrap();
        assert!(settings.filter_records(&records).is_empty());
    }
}
