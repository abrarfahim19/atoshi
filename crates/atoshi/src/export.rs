//! `atoshi export <folder> [--domains] [--authors] [--private]`: the user's
//! data as plain files they can take to a frontier model. Sites, X authors and
//! Private time are left out unless asked for. Exported files are not sealed.

use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use atoshi_core::twin::{Twin, View};
use atoshi_core::x::{Mirror, XBatch, XLog};
use atoshi_core::{Category, EpisodeKind, Record, Store};
use serde_json::{Value, json};

use crate::{key, paths};

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub domains: bool,
    pub authors: bool,
    pub private: bool,
}

pub struct Files {
    pub twin_md: String,
    pub episodes_jsonl: String,
    pub x_posts_jsonl: String,
    pub readme_md: String,
}

pub fn run(args: &[String]) -> ExitCode {
    let Some(folder) = args.first().filter(|arg| !arg.starts_with("--")) else {
        eprintln!("usage: atoshi export <folder> [--domains] [--authors] [--private]");
        return ExitCode::from(2);
    };
    let options = Options {
        domains: args.iter().any(|a| a == "--domains"),
        authors: args.iter().any(|a| a == "--authors"),
        private: args.iter().any(|a| a == "--private"),
    };
    let result = key::store_key().map_err(|e| e.to_string()).and_then(|key| {
        let mut records = Store::open(paths::data_dir().join("episodes"), &key)
            .and_then(|s| s.read_all())
            .map_err(|e| e.to_string())?;
        crate::data::enrich_records(&mut records);
        let settings = crate::data::tracking_settings();
        let records = settings.filter_records(&records);
        let batches = if settings.is_category_enabled(Category::Social) {
            XLog::open(paths::data_dir().join("x"), &key).and_then(|l| l.read_all()).unwrap_or_default()
        } else {
            Vec::new()
        };
        let files = export(&records, &batches, options, SystemTime::now());
        write(Path::new(folder), &files).map_err(|e| e.to_string())
    });
    match result {
        Ok(()) => {
            println!("Exported to {folder} (plain text: it is no longer sealed).");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("atoshi export: {error}");
            ExitCode::FAILURE
        }
    }
}

fn write(folder: &Path, files: &Files) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("twin.md"), &files.twin_md)?;
    fs::write(folder.join("episodes.jsonl"), &files.episodes_jsonl)?;
    fs::write(folder.join("x_posts.jsonl"), &files.x_posts_jsonl)?;
    fs::write(folder.join("README.md"), &files.readme_md)
}

pub fn export(records: &[Record], batches: &[XBatch], options: Options, now: SystemTime) -> Files {
    let records: Vec<&Record> = records
        .iter()
        .filter(|r| !matches!(&r.episode.kind, EpisodeKind::Active(p) if atoshi_core::labels::is_system_idle_app(&p.app_id, &p.app_name)))
        .filter(|r| options.private || r.label.category != Category::Private)
        .collect();
    let episodes_jsonl: String = records.iter().map(|r| episode_json(r, options).to_string() + "\n").collect();
    let x_posts_jsonl: String = batches
        .iter()
        .flat_map(|batch| {
            batch.posts.iter().map(move |post| {
                let mut row = json!({
                    "seen_at": millis(batch.at),
                    "hour": batch.hour,
                    "surface": batch.surface,
                    "format": post.format,
                    "topic": post.topic,
                    "seen_s": post.seen.as_secs_f64(),
                    "viewable": post.viewable,
                    "actions": post.actions,
                });
                if options.authors {
                    row["author"] = json!(post.author);
                }
                row.to_string() + "\n"
            })
        })
        .collect();
    let owned: Vec<Record> = records.iter().map(|r| (*r).clone()).collect();
    Files { twin_md: twin_md(&owned, batches, options, now), episodes_jsonl, x_posts_jsonl, readme_md: README.to_string() }
}

fn episode_json(record: &Record, options: Options) -> Value {
    let e = &record.episode;
    let mut row = json!({
        "start": millis(e.start),
        "end": millis(e.end),
        "duration_s": e.duration().as_secs_f64(),
        "attended_s": e.metrics.attended.as_secs_f64(),
        "keys": e.metrics.keys,
        "clicks": e.metrics.clicks,
        "scrolls": e.metrics.scrolls,
        "words": e.metrics.words,
        "max_scroll_pct": e.metrics.max_scroll_pct,
        "break": matches!(e.kind, EpisodeKind::Break),
        "app": match &e.kind { EpisodeKind::Active(p) => Some(p.app_name.clone()), EpisodeKind::Break => None },
        "category": record.label.category.name(),
        "content_type": record.label.content_type.name(),
        "activity": record.label.activity.map(|a| a.name()),
        "intent": record.intent.map(|i| i.name()),
        "topic": record.topic,
        "source": match record.source { atoshi_core::Source::Live => "live", atoshi_core::Source::Backfill => "backfill" },
        "continued": e.continued,
    });
    if options.domains
        && let EpisodeKind::Active(place) = &e.kind
    {
        row["site"] = json!(place.url.as_ref().map(|_| atoshi_core::twin::site(record)));
        row["url"] = json!(place.url);
        row["title"] = json!(place.title);
    }
    row
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn twin_md(records: &[Record], batches: &[XBatch], options: Options, now: SystemTime) -> String {
    let twin = Twin::build(records, now, View::LongTerm);
    let lately = Twin::build(records, now, View::Now);
    let percent = |share: f64| format!("{:.0}%", share * 100.0);
    let mut md = String::from("# My Twin (exported from Atoshi)\n\n");
    md.push_str("Atoshi builds this on my own computer from how I browse and what I see on X. It is my data; please use it to understand me better. ");
    md.push_str("Weights decay with age (Long-term: 90-day half-life; Now: last 28 days, 7-day half-life). Confidence (0–1) grows with the evidence behind each item.\n\n");

    md.push_str("## Taste: what I spend time on (Long-term)\n\n| Category | Topic | Time | Confidence |\n|---|---|---|---|\n");
    for category in &twin.root.children {
        for topic in category.children.iter().take(8) {
            md.push_str(&format!(
                "| {} | {} | {} | {:.2} |\n",
                category.name,
                topic.name,
                crate::show::short(std::time::Duration::from_secs_f64(topic.weight.max(0.0))),
                topic.confidence()
            ));
        }
    }
    md.push_str("\n## Where my time goes\n\n");
    for (name, view) in [("Lately (28 days)", &lately), ("Long-term", &twin)] {
        let shares: Vec<String> = view.category_shares.iter().map(|(c, s)| format!("{c} {}", percent(*s))).collect();
        md.push_str(&format!("- **{name}:** {}\n", if shares.is_empty() { "—".into() } else { shares.join(", ") }));
    }
    let formats: Vec<String> = twin.content_type_shares.iter().map(|(c, s)| format!("{c} {}", percent(*s))).collect();
    md.push_str(&format!("- **Formats:** {}\n", formats.join(", ")));
    let activities: Vec<String> = twin
        .activity_time
        .iter()
        .map(|(a, secs)| format!("{a} {}", crate::show::short(std::time::Duration::from_secs_f64(secs.max(0.0)))))
        .collect();
    md.push_str(&format!("- **Activities:** {}\n", activities.join(", ")));
    md.push_str(&format!(
        "\n## Habits\n\n- Median focus run: {:.0} min; longest: {:.0} min; breaks: {}\n- Quick re-checks of a site I had just left: {}\n",
        twin.focus.median_run / 60.0,
        twin.focus.longest_run / 60.0,
        twin.focus.breaks,
        twin.checks.count
    ));
    if options.domains && !twin.checks.sites.is_empty() {
        let sites: Vec<String> = twin.checks.sites.iter().take(5).map(|(s, n)| format!("{s} ({n})")).collect();
        md.push_str(&format!("- Most re-checked: {}\n", sites.join(", ")));
    }

    let mirror = Mirror::build(batches, now, View::LongTerm);
    if mirror.viewable_posts > 0.0 {
        md.push_str(&format!(
            "\n## On X (my Mirror of X's view of me)\n\n- Posts I actually looked at: {:.0}; scrolled past in under a second: {}\n",
            mirror.viewable_posts,
            percent(mirror.skim_share)
        ));
        for facet in &mirror.root.children {
            if facet.name == "Authors" && !options.authors {
                continue;
            }
            let items: Vec<String> = facet.children.iter().take(8).map(|c| c.name.clone()).collect();
            md.push_str(&format!("- **{}:** {}\n", facet.name, items.join(", ")));
        }
    }
    md.push_str("\n_Files: episodes.jsonl (one Episode per line), x_posts.jsonl (one post seen on X per line); README.md explains every field._\n");
    md
}

const README: &str = r#"# Atoshi export

Plain-text copies of what Atoshi keeps. These files are no longer sealed: keep them as safe as you would your browsing history.

## twin.md

A readable summary of the Twin, written to paste into a frontier model (Claude, GPT, Gemini) for deeper reflection.

## episodes.jsonl

One Episode per line: a continuous stretch of time in one place.

| Field | Meaning |
|---|---|
| `start`, `end` | Milliseconds since 1970-01-01 UTC |
| `duration_s` | Length of the Episode in seconds |
| `attended_s` | Seconds the user was present (recent input, or something playing) |
| `keys`, `clicks`, `scrolls` | How many key presses, clicks and scrolls; never which |
| `words`, `max_scroll_pct` | Page word count and maximum scroll depth (0–100%) on browser pages |
| `break` | True for a Break: no input for 3 minutes and nothing playing |
| `app` | The app's name; null for Breaks |
| `category` | What the site or app is for (Social, News, Entertainment, Learning, Reference, Work, Communication, Shopping, Search, AI, Private, Unclassified) |
| `content_type` | The form of the page (Feed, Article, Video, Short, Thread, Search, Product, Docs, Code, Chat, Other) |
| `activity` | What the user was doing (Coding, Writing, Reading, Watching, Scrolling, Messaging, Searching, Break), or null |
| `intent` | Concrete task inferred across recent Episodes (Debugging, CodeReview, DocsLookup, DeepReading, Writing, Research, Shopping, FeedSkimming), or null |
| `topic` | What the page was about, as a Topics-taxonomy path, or null |
| `source` | `live` (measured) or `backfill` (from browser history: no time measured) |
| `continued` | True when a long stretch was split and this part continues the previous line |
| `site`, `url`, `title` | Only with `--domains` |

## x_posts.jsonl

One post seen on X per line. Post text and post ids are never kept.

| Field | Meaning |
|---|---|
| `seen_at` | When the batch was recorded, milliseconds since 1970-01-01 UTC |
| `hour` | Local hour of day, 0–23 |
| `surface` | for_you, following, search, post, profile or other |
| `format` | text, image, video, link or quote |
| `topic` | What the post was about, or null |
| `seen_s` | Seconds the post was at least half on screen |
| `viewable` | True when it was on screen long enough to count (1 s, 2 s for video) |
| `actions` | like, reply, repost, bookmark, share, follow, not_interested, mute, block, report |
| `author` | Only with `--authors` |
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use atoshi_core::episode::{Episode, Metrics, Place};
    use atoshi_core::labels::{ContentType, Label};
    use atoshi_core::x::XPost;
    use std::time::Duration;

    fn record(category: Category) -> Record {
        let place = Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave Browser".into(),
            title: Some("Secret page title".into()),
            url: Some("https://secret.example.com/page".into()),
        };
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(1_800_000_000 - 3600),
                end: UNIX_EPOCH + Duration::from_secs(1_800_000_000 - 3300),
                kind: EpisodeKind::Active(place),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(250), ..Metrics::default() },
            },
            label: Label { category, content_type: ContentType::Article, activity: None },
            topic: Some("/Sports/Soccer".into()),
            intent: Some(atoshi_core::Intent::DeepReading),
            source: atoshi_core::Source::Live,
        }
    }

    fn batch() -> XBatch {
        let post = XPost {
            author: Some("someone_secret".into()),
            format: "text".into(),
            topic: Some("/Sports/Soccer".into()),
            seen: Duration::from_secs(4),
            viewable: true,
            actions: vec!["like".into()],
        };
        XBatch { at: UNIX_EPOCH + Duration::from_secs(1_800_000_000 - 60), hour: 20, surface: "for_you".into(), posts: vec![post] }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    #[test]
    fn a_default_export_names_no_site_author_or_private_time() {
        let files = export(&[record(Category::News), record(Category::Private)], &[batch()], Options::default(), now());
        let all = [&files.twin_md, &files.episodes_jsonl, &files.x_posts_jsonl].map(|s| s.as_str()).concat();
        for leak in ["secret.example", "Secret page", "someone_secret"] {
            assert!(!all.contains(leak), "default export leaked `{leak}`");
        }
        assert_eq!(files.episodes_jsonl.lines().count(), 1, "the Private Episode stays out");
        assert!(files.twin_md.contains("Soccer"));
    }

    #[test]
    fn options_add_sites_and_authors() {
        let options = Options { domains: true, authors: true, private: true };
        let files = export(&[record(Category::News)], &[batch()], options, now());
        assert!(files.episodes_jsonl.contains("secret.example.com"));
        assert!(files.x_posts_jsonl.contains("someone_secret"));
    }

    #[test]
    fn the_readme_documents_every_exported_field() {
        let options = Options { domains: true, authors: true, private: true };
        let files = export(&[record(Category::News)], &[batch()], options, now());
        for line in [files.episodes_jsonl.lines().next().unwrap(), files.x_posts_jsonl.lines().next().unwrap()] {
            let row: Value = serde_json::from_str(line).unwrap();
            for field in row.as_object().unwrap().keys() {
                assert!(files.readme_md.contains(&format!("`{field}`")), "README does not document `{field}`");
            }
        }
    }
}
