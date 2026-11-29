//! The one Atoshi binary. `atoshi` runs the app; `atoshi mcp` and
//! `atoshi native-host` are thin relays to it that Agents and the browser launch.

mod access;
mod agent;
mod backends;
mod browser;
mod cloud_chat;
mod consent;
#[cfg(target_os = "macos")]
mod dashboard;
mod data;
mod decide_cmd;
mod export;
mod install;
mod key;
mod ledger_cmd;
mod mcp;
#[cfg(target_os = "macos")]
mod menubar;
mod oracle;
mod paths;
mod relabel_cmd;
mod relay;
mod server;
mod show;
#[cfg(target_os = "macos")]
mod snapshot;
mod stop;
mod twin_cmd;
mod two_factor;
mod ui_api;
mod view;

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use atoshi_core::x::{XBatch, XLog, XPost};
use atoshi_core::{Category, Episode, EpisodeBuilder, Intent, Record, Rules, Signal, SignalKind, Source, Store};

const USAGE: &str = "usage: atoshi [pause | resume | status | ui [--port 8787] | settings [status|enable <Class>|disable <Class>|preset <name>] | provider [status|local|set <gemini|claude|openai|custom> --key <k> --accept-risk|test|clear] | 2fa [status|vonage --key <k> --secret <s> [--from <id>]|remove] | chat [--long] <question> | ask <question> [opt1 opt2...] | relabel | ingest [json] | theme [list|default|cyberpunk|nord|terminal|<file.css>] | backend [status|auto|distil|gemini|embed] | decide --evidence <state> --question <q> <opt1> <opt2>... | twin [--long] [--x] | ledger | page <file.html> | snapshot <out.png> | export <folder> [--domains] [--authors] [--private] | mcp | native-host | install-native-host <extension-id>]";

/// How often presence is sampled and held Episodes are released (≤ 0.1 wakeups/s).
const TICK: Duration = Duration::from_secs(10);

/// While true, every Sensor is off and anything still arriving is dropped.
pub static PAUSED: AtomicBool = AtomicBool::new(false);

/// What the Episode thread receives.
pub enum Event {
    /// The user paused Atoshi: drop the Episode in progress.
    Pause,
    Resume,
    Signal(Signal),
    /// Past visits from the browser's history (Backfill).
    Backfill(Vec<browser::Visit>),
    /// Posts seen on X since the last batch.
    X { surface: String, posts: Vec<browser::SeenPost> },
    /// Ctrl-C or SIGTERM: close every open Episode, then exit.
    Stop,
}

pub type Events = Sender<Event>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => app(),
        Some("mcp") => mcp::relay(),
        Some("native-host") => relay::native_host(),
        // Browsers start the host with the caller's origin (Chrome) or manifest path (Firefox).
        Some(origin) if origin.starts_with("chrome-extension://") || origin.ends_with(".json") => {
            relay::native_host()
        }
        Some("install-native-host") => install::native_host(args.get(1).map(String::as_str)),
        Some("settings") => ui_api::settings_cmd(&args[1..]),
        Some("provider") => cloud_chat::provider_cmd(&args[1..]),
        Some("2fa") => two_factor::two_factor_cmd(&args[1..]),
        Some("chat" | "ask-twin") => ui_api::chat_cmd(&args[1..]),
        Some("ui") => ui_api::ui_cmd(&args[1..]),
        Some("ask") => oracle::ask_cmd(&args[1..]),
        Some("seed-demo") => oracle::seed_demo(),
        Some("relabel") => relabel_cmd::run(&args[1..]),
        Some("ingest") => relay::ingest(&args[1..]),
        Some("theme") => view::theme_cmd(&args[1..]),
        Some("backend") => decide_cmd::backend(&args[1..]),
        Some("decide") => decide_cmd::decide(&args[1..]),
        Some("twin") => twin_cmd::run(&args[1..]),
        Some("ledger") => ledger_cmd::run(),
        Some("page") => write_page(args.get(1)),
        #[cfg(target_os = "macos")]
        Some("snapshot") => snapshot::run(&args[1..]),
        Some("export") => export::run(&args[1..]),
        Some(command @ ("pause" | "resume" | "status")) => relay::control(command),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("atoshi: unknown command `{other}`\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(target_os = "macos")]
fn app() -> ExitCode {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        eprintln!("atoshi: the app must run on the main thread");
        return ExitCode::FAILURE;
    };
    let store = match key::store_key().and_then(|key| Store::open(paths::data_dir().join("episodes"), &key)) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("atoshi: cannot open the store: {error}");
            return ExitCode::FAILURE;
        }
    };
    let x_log = match key::store_key().and_then(|key| XLog::open(paths::data_dir().join("x"), &key)) {
        Ok(log) => log,
        Err(error) => {
            eprintln!("atoshi: cannot open the X log: {error}");
            return ExitCode::FAILURE;
        }
    };
    let (events, receiver) = std::sync::mpsc::channel::<Event>();
    std::thread::spawn(move || build_episodes(receiver, store, x_log));
    stop::on_stop(events.clone());
    if let Err(error) = server::serve(events.clone()) {
        eprintln!("atoshi: {error}");
        return ExitCode::FAILURE;
    }
    if let Err(error) = ui_api::serve() {
        eprintln!("atoshi: warning: dashboard interactive API unavailable ({error})");
    }
    data::labels();
    data::topic_model();
    // A menu-bar app with no Dock icon; it also shows Atoshi's own permission prompts.
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(objc2_app_kit::NSApplicationActivationPolicy::Accessory);
    if !atoshi_sensors_macos::accessibility_trusted(true) {
        eprintln!(
            "atoshi: recording app names only until Accessibility is granted \
             (System Settings › Privacy & Security › Accessibility)"
        );
    }
    let focus_events = events.clone();
    let sensors = atoshi_core::sensor::Sensors::start(vec![
        Box::new(atoshi_sensors_macos::FocusSensor::new(move |signal| {
            let _ = focus_events.send(Event::Signal(signal));
        })),
        Box::new(server::BrowserSensor::new()),
    ]);
    menubar::install(mtm, sensors, events);
    app.run();
    ExitCode::SUCCESS
}

#[cfg(not(target_os = "macos"))]
fn app() -> ExitCode {
    eprintln!("atoshi: Linux Sensors are not built yet (prd.json)");
    ExitCode::FAILURE
}

/// `atoshi page <file.html>`: writes the dashboard page to a file, e.g. to
/// open it in a browser where there is no native window yet.
fn write_page(path: Option<&String>) -> ExitCode {
    let Some(path) = path else {
        eprintln!("usage: atoshi page <file.html>");
        return ExitCode::from(2);
    };
    match view::current_page().and_then(|html| std::fs::write(path, html).map_err(|e| e.to_string())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("atoshi page: {error}");
            ExitCode::FAILURE
        }
    }
}

enum SealTask {
    Live(Vec<Episode>),
    Backfill(Vec<browser::Visit>),
    Flush(Sender<()>),
}

/// Turns Signals into Episodes on a fast, non-blocking loop; closed Episodes
/// and Backfill batches are handed to a dedicated sealer thread so Decision
/// Model IPC/HTTP calls never stall `Event::Pause`, `Event::Stop`, or `Presence`.
fn build_episodes(events: Receiver<Event>, store: Store, x_log: XLog) {
    let mut builder = EpisodeBuilder::new(Rules::default());
    let mut today = Today::from_store(&store);
    today.show();
    let (seal_tx, seal_rx) = std::sync::mpsc::channel::<SealTask>();
    std::thread::spawn(move || seal_episodes(seal_rx, store));
    #[cfg(target_os = "macos")]
    let mut presence = atoshi_sensors_macos::Presence::new();
    let mut next_tick = Instant::now();
    loop {
        let mut closed = match events.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
            Ok(Event::Signal(signal)) if !PAUSED.load(Ordering::SeqCst) => {
                let mut out = Vec::new();
                #[cfg(target_os = "macos")]
                if matches!(signal.kind, SignalKind::AppFocus { .. } | SignalKind::Page { .. }) {
                    for s in presence.sample() {
                        out.extend(builder.push(s));
                    }
                }
                out.extend(builder.push(signal));
                out
            }
            Ok(Event::Signal(_)) => Vec::new(),
            Ok(Event::Pause) => {
                #[cfg(target_os = "macos")]
                {
                    presence = atoshi_sensors_macos::Presence::new();
                }
                println!("{} Paused: the Episode in progress was dropped", show::clock(SystemTime::now()));
                builder.pause()
            }
            Ok(Event::Resume) => {
                #[cfg(target_os = "macos")]
                {
                    presence = atoshi_sensors_macos::Presence::new();
                }
                println!("{} Resumed", show::clock(SystemTime::now()));
                Vec::new()
            }
            Ok(Event::Backfill(visits)) => {
                let _ = seal_tx.send(SealTask::Backfill(visits));
                Vec::new()
            }
            Ok(Event::X { surface, posts }) => {
                keep_x(&x_log, surface, posts);
                Vec::new()
            }
            Ok(Event::Stop) => {
                let flushed = builder.flush(SystemTime::now());
                if !flushed.is_empty() {
                    for episode in &flushed {
                        today.add(episode);
                    }
                    let _ = seal_tx.send(SealTask::Live(flushed));
                }
                let (ack_tx, ack_rx) = std::sync::mpsc::channel();
                let _ = seal_tx.send(SealTask::Flush(ack_tx));
                let _ = ack_rx.recv_timeout(Duration::from_secs(4));
                let _ = std::fs::remove_file(paths::socket());
                std::process::exit(0);
            }
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if Instant::now() >= next_tick {
            if !PAUSED.load(Ordering::SeqCst) {
                #[cfg(target_os = "macos")]
                for signal in presence.sample() {
                    closed.extend(builder.push(signal));
                }
                closed.extend(builder.tick(SystemTime::now()));
            }
            next_tick = Instant::now() + TICK;
        }
        if !closed.is_empty() {
            for episode in &closed {
                today.add(episode);
            }
            today.show();
            let _ = seal_tx.send(SealTask::Live(closed));
        }
    }
}

fn seal_episodes(tasks: Receiver<SealTask>, store: Store) {
    let mut recent: Vec<Episode> = Vec::new();
    while let Ok(task) = tasks.recv() {
        match task {
            SealTask::Live(episodes) => keep(&store, episodes, &mut recent),
            SealTask::Backfill(visits) => backfill(&store, visits),
            SealTask::Flush(done) => {
                let _ = done.send(());
                return;
            }
        }
    }
}

/// Today's Attended Time, for the menu bar.
struct Today {
    day: (i32, i32),
    attended: Duration,
}

impl Today {
    fn from_store(store: &Store) -> Self {
        let now = SystemTime::now();
        let day = show::local_day(now);
        let settings = data::tracking_settings();
        let mut recent_records = store
            .read(now - Duration::from_secs(86_400), now + Duration::from_secs(1))
            .unwrap_or_default();
        data::enrich_records(&mut recent_records);
        let attended = recent_records
            .iter()
            .filter(|record| {
                record.source == Source::Live
                    && show::local_day(record.episode.start) == day
                    && !matches!(&record.episode.kind, atoshi_core::EpisodeKind::Active(p) if atoshi_core::labels::is_system_idle_app(&p.app_id, &p.app_name))
                    && settings.allows_record(record)
            })
            .map(|record| record.episode.metrics.attended)
            .sum();
        Self { day, attended }
    }

    fn add(&mut self, episode: &Episode) {
        let day = show::local_day(episode.start);
        if day != self.day {
            *self = Self { day, attended: Duration::ZERO };
        }
        self.attended += episode.metrics.attended;
    }

    fn show(&self) {
        #[cfg(target_os = "macos")]
        {
            let attended = self.attended;
            dispatch2::DispatchQueue::main().exec_async(move || menubar::set_today(attended));
        }
    }
}

/// Seals a batch of posts seen on X. Each post's text picks its Topic here,
/// in memory, and is dropped. Skips storage when `Social` is disabled in Settings.
fn keep_x(x_log: &XLog, surface: String, seen: Vec<browser::SeenPost>) {
    if !data::tracking_settings().is_category_enabled(Category::Social) {
        return;
    }
    let now = SystemTime::now();
    let posts: Vec<XPost> = seen
        .into_iter()
        .map(|post| {
            let topic = data::topic_model()
                .filter(|_| post.viewable && !post.text.trim().is_empty())
                .and_then(|(model, topics)| topics.guess(model, &post.text))
                .filter(|guess| !guess.topic.private)
                .map(|guess| guess.topic.path.clone());
            XPost { author: post.author, format: post.format, topic, seen: post.visible, viewable: post.viewable, actions: post.actions }
        })
        .collect();
    let viewable = posts.iter().filter(|p| p.viewable).count();
    let actions: usize = posts.iter().map(|p| p.actions.len()).sum();
    println!("{} X · {surface}: {} posts seen, {viewable} long enough to count, {actions} actions", show::clock(now), posts.len());
    let batch = XBatch { at: now, hour: show::local_hour(now), surface, posts };
    if let Err(error) = x_log.append(&batch) {
        eprintln!("atoshi: could not store an X batch: {error}");
    }
}

/// Stores past visits as backfilled Records, skipping any already stored.
fn backfill(store: &Store, visits: Vec<browser::Visit>) {
    let (Some(from), Some(to)) = (visits.iter().map(|v| v.at).min(), visits.iter().map(|v| v.at).max()) else { return };
    let mut seen: std::collections::HashSet<(String, SystemTime)> = store
        .read(from, to + Duration::from_millis(1))
        .unwrap_or_default()
        .into_iter()
        .filter(|record| record.source == Source::Backfill)
        .filter_map(|record| match record.episode.kind {
            atoshi_core::EpisodeKind::Active(place) => Some((place.url?, record.episode.start)),
            atoshi_core::EpisodeKind::Break => None,
        })
        .collect();
    let mut stored = 0;
    for visit in visits {
        if !seen.insert((visit.url.clone(), visit.at)) {
            continue;
        }
        let place = atoshi_core::Place {
            app_id: "com.brave.Browser".into(),
            app_name: "Brave Browser".into(),
            title: Some(visit.title),
            url: Some(visit.url),
        };
        let episode = Episode {
            start: visit.at,
            end: visit.at,
            kind: atoshi_core::EpisodeKind::Active(place),
            continued: false,
            metrics: atoshi_core::Metrics::default(),
        };
        let (label, topic) = data::meaning(&episode);
        let intent = Intent::heuristic(label, 0, 30, 0);
        if !data::tracking_settings().allows_episode(&episode.kind, label, intent) {
            continue;
        }
        if store.append(&Record { episode, label, topic, intent, source: Source::Backfill }).is_ok() {
            stored += 1;
        }
    }
    eprintln!("atoshi: backfilled {stored} visits");
}

/// Seals each closed Episode with its meaning into the store, and prints it.
/// Episodes matching a class muted in `Settings` are skipped before sealing.
fn keep(store: &Store, episodes: Vec<Episode>, recent: &mut Vec<Episode>) {
    let settings = data::tracking_settings();
    for episode in episodes {
        let (label, topic, intent) = data::meaning_with_context(recent, &episode);
        if !settings.allows_episode(&episode.kind, label, intent) {
            continue;
        }
        println!("{}", show::episode_line_with(&episode, label, topic.as_deref(), intent));
        if recent.len() >= 3 {
            recent.remove(0);
        }
        recent.push(episode.clone());
        if let Err(error) = store.append(&Record { episode, label, topic, intent, source: Source::Live }) {
            eprintln!("atoshi: could not store an Episode: {error}");
        }
    }
}
