//! The store: one append-only file per day (UTC), each Record sealed with
//! XChaCha20-Poly1305 under a key the OS keeps (ADR 0004). It holds Records,
//! meaning Episodes and their labels, and nothing else.

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::seal::{Sealer, corrupt};

use crate::episode::{Episode, EpisodeKind, Metrics, Place};
use crate::labels::{Intent, Label};

/// Where a Record came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Live,
    Backfill,
}

/// What Atoshi keeps about one Episode.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub episode: Episode,
    pub label: Label,
    /// The Topic path, e.g. `/Computers & Electronics/Programming`.
    pub topic: Option<String>,
    /// Concrete task intent inferred across recent Episodes.
    pub intent: Option<Intent>,
    pub source: Source,
}

pub struct Store {
    dir: PathBuf,
    sealer: Sealer,
}

impl Store {
    /// Opens (creating if needed) the store in `dir`, sealed with `key`.
    pub fn open(dir: impl Into<PathBuf>, key: &[u8; 32]) -> io::Result<Self> {
        let dir = dir.into();
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        Ok(Self { dir, sealer: Sealer::new(key) })
    }

    /// Appends one Record to the file of the day its Episode started.
    pub fn append(&self, record: &Record) -> io::Result<()> {
        let plain = serde_json::to_vec(&record.to_json()).map_err(io::Error::other)?;
        self.sealer.append(&self.day_file(record.episode.start), &plain)
    }

    /// Every Record whose Episode started in `[from, to)`.
    pub fn read(&self, from: SystemTime, to: SystemTime) -> io::Result<Vec<Record>> {
        let mut records = Vec::new();
        let mut day = day_number(from);
        while day <= day_number(to) {
            let path = self.dir.join(format!("{}.sealed", civil_date(day)));
            if path.exists() {
                records.extend(self.read_file(&path)?.into_iter().filter(|r| r.episode.start >= from && r.episode.start < to));
            }
            day += 1;
        }
        Ok(records)
    }

    /// Every stored Record, oldest day first.
    pub fn read_all(&self) -> io::Result<Vec<Record>> {
        let mut days: Vec<PathBuf> = fs::read_dir(&self.dir)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "sealed"))
            .collect();
        days.sort();
        let mut records = Vec::new();
        for day in days {
            records.extend(self.read_file(&day)?);
        }
        Ok(records)
    }

    /// Deletes one day, e.g. `2026-11-26`.
    pub fn delete_day(&self, date: &str) -> io::Result<()> {
        let valid = date.len() == 10
            && date.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            });
        if !valid {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "date must be YYYY-MM-DD"));
        }
        fs::remove_file(self.dir.join(format!("{date}.sealed")))
    }

    fn read_file(&self, path: &Path) -> io::Result<Vec<Record>> {
        self.sealer
            .read(path)?
            .iter()
            .map(|plain| {
                let value: Value = serde_json::from_slice(plain).map_err(|_| corrupt(path))?;
                Record::from_json(&value).ok_or_else(|| corrupt(path))
            })
            .collect()
    }

    fn day_file(&self, t: SystemTime) -> PathBuf {
        self.dir.join(format!("{}.sealed", civil_date(day_number(t))))
    }
}

/// Random bytes from the OS (`/dev/urandom`).
pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn from_millis(ms: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(ms)
}

pub(crate) fn day_number(t: SystemTime) -> i64 {
    (t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 86_400) as i64
}

/// `YYYY-MM-DD` for days since 1970-01-01 (Howard Hinnant's civil_from_days).
pub(crate) fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

impl Record {
    fn to_json(&self) -> Value {
        let e = &self.episode;
        let place = match &e.kind {
            EpisodeKind::Active(p) => json!({ "app_id": p.app_id, "app_name": p.app_name, "title": p.title, "url": p.url }),
            EpisodeKind::Break => Value::Null,
        };
        json!({
            "start": millis(e.start),
            "end": millis(e.end),
            "place": place,
            "continued": e.continued,
            "attended_ms": e.metrics.attended.as_millis() as u64,
            "keys": e.metrics.keys,
            "clicks": e.metrics.clicks,
            "scrolls": e.metrics.scrolls,
            "words": e.metrics.words,
            "max_scroll_pct": e.metrics.max_scroll_pct,
            "category": self.label.category.name(),
            "content_type": self.label.content_type.name(),
            "activity": self.label.activity.map(|a| a.name()),
            "topic": self.topic,
            "intent": self.intent.map(|i| i.name()),
            "source": match self.source { Source::Live => "live", Source::Backfill => "backfill" },
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let text = |key: &str| v.get(key).and_then(Value::as_str);
        let number = |key: &str| v.get(key).and_then(Value::as_u64);
        let kind = match v.get("place") {
            Some(Value::Object(p)) => EpisodeKind::Active(Place {
                app_id: p.get("app_id")?.as_str()?.to_string(),
                app_name: p.get("app_name")?.as_str()?.to_string(),
                title: p.get("title").and_then(Value::as_str).map(String::from),
                url: p.get("url").and_then(Value::as_str).map(String::from),
            }),
            _ => EpisodeKind::Break,
        };
        let episode = Episode {
            start: from_millis(number("start")?),
            end: from_millis(number("end")?),
            kind,
            continued: v.get("continued")?.as_bool()?,
            metrics: Metrics {
                attended: Duration::from_millis(number("attended_ms")?),
                keys: number("keys")?,
                clicks: number("clicks")?,
                scrolls: number("scrolls")?,
                words: number("words").unwrap_or(0) as u32,
                max_scroll_pct: number("max_scroll_pct").unwrap_or(0).min(100) as u8,
            },
        };
        let label = Label {
            category: text("category")?.parse().ok()?,
            content_type: text("content_type")?.parse().ok()?,
            activity: match text("activity") {
                Some(activity) => Some(activity.parse().ok()?),
                None => None,
            },
        };
        let intent = text("intent").and_then(|s| s.parse().ok());
        let source = if text("source")? == "backfill" { Source::Backfill } else { Source::Live };
        Some(Self { episode, label, topic: text("topic").map(String::from), intent, source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::{Activity, Category, ContentType};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atoshi-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn record(start_secs: u64, url: Option<&str>) -> Record {
        let place = Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave Browser".into(),
            title: Some("Rust async explained".into()),
            url: url.map(String::from),
        };
        Record {
            episode: Episode {
                start: UNIX_EPOCH + Duration::from_secs(start_secs),
                end: UNIX_EPOCH + Duration::from_secs(start_secs + 95),
                kind: EpisodeKind::Active(place),
                continued: false,
                metrics: Metrics { attended: Duration::from_secs(80), keys: 3, clicks: 1, scrolls: 40, words: 1200, max_scroll_pct: 75 },
            },
            label: Label { category: Category::Learning, content_type: ContentType::Article, activity: Some(Activity::Reading) },
            topic: Some("/Computers & Electronics/Programming/Programming Languages".into()),
            intent: Some(Intent::DeepReading),
            source: Source::Live,
        }
    }

    #[test]
    fn records_round_trip_through_sealed_day_files() {
        let dir = temp_dir("round-trip");
        let store = Store::open(&dir, &[7; 32]).unwrap();
        let day = 1_764_115_200; // 2025-11-26 00:00 UTC
        let records = vec![record(day + 10, Some("https://medium.com/@a/rust-async")), record(day + 3600, None)];
        for r in &records {
            store.append(r).unwrap();
        }
        let read = store.read(UNIX_EPOCH + Duration::from_secs(day), UNIX_EPOCH + Duration::from_secs(day + 86_400)).unwrap();
        assert_eq!(read, records);
        assert!(dir.join("2025-11-26.sealed").exists());
    }

    #[test]
    fn a_day_file_reveals_no_url_or_title() {
        let dir = temp_dir("opaque");
        let store = Store::open(&dir, &[9; 32]).unwrap();
        store.append(&record(1_764_115_210, Some("https://medium.com/@a/rust-async"))).unwrap();
        let bytes = fs::read(dir.join("2025-11-26.sealed")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("medium") && !text.contains("Rust async"));
    }

    #[test]
    fn the_wrong_key_cannot_read_a_day() {
        let dir = temp_dir("wrong-key");
        Store::open(&dir, &[1; 32]).unwrap().append(&record(1_764_115_210, None)).unwrap();
        let other = Store::open(&dir, &[2; 32]).unwrap();
        let day = UNIX_EPOCH + Duration::from_secs(1_764_115_200);
        assert!(other.read(day, day + Duration::from_secs(86_400)).is_err());
    }

    #[test]
    fn civil_dates_are_right() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_418), "2025-11-26");
        assert_eq!(civil_date(11_016), "2000-02-29");
    }
}
