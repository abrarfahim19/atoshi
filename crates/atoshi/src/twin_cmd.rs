//! `atoshi twin [--long]`: prints the Twin's tree, with Confidence as heat,
//! and the v0 Lenses. Everything here stays on this machine.

use std::process::ExitCode;
use std::time::SystemTime;

use atoshi_core::twin::{Node, Twin, View, confidence};
use atoshi_core::x::{Mirror, XLog};
use atoshi_core::{Category, Store};

use crate::{data, key, paths};

pub fn run(args: &[String]) -> ExitCode {
    let view = if args.iter().any(|arg| arg == "--long") { View::LongTerm } else { View::Now };
    if args.iter().any(|arg| arg == "--x") {
        return run_x(view);
    }
    let all_records = match key::store_key()
        .and_then(|key| Store::open(paths::data_dir().join("episodes"), &key))
        .and_then(|store| store.read_all())
    {
        Ok(records) => records,
        Err(error) => {
            eprintln!("atoshi twin: {error}");
            return ExitCode::FAILURE;
        }
    };
    let records = data::tracking_settings().filter_records(&all_records);
    let twin = Twin::build(&records, SystemTime::now(), view);
    print!("{}", render(&twin));
    ExitCode::SUCCESS
}

/// `atoshi twin --x`: the X Mirror.
fn run_x(view: View) -> ExitCode {
    let batches = if !data::tracking_settings().is_category_enabled(Category::Social) {
        Vec::new()
    } else {
        match key::store_key()
            .and_then(|key| XLog::open(paths::data_dir().join("x"), &key))
            .and_then(|log| log.read_all())
        {
            Ok(batches) => batches,
            Err(error) => {
                eprintln!("atoshi twin --x: {error}");
                return ExitCode::FAILURE;
            }
        }
    };
    let mirror = Mirror::build(&batches, SystemTime::now(), view);
    let title = match view {
        View::Now => "X Mirror · Now (last 28 days)",
        View::LongTerm => "X Mirror · Long-term",
    };
    let mut out = format!("{title}\n\n");
    tree(&mirror.root, "", true, true, &mut out, &|weight| format!("{weight:.1}"));
    out.push_str(&format!(
        "\nPosts that counted  {:.0}\nScrolled past      {:.0}%\n",
        mirror.viewable_posts,
        mirror.skim_share * 100.0
    ));
    print!("{out}");
    ExitCode::SUCCESS
}

pub fn render(twin: &Twin) -> String {
    let title = match twin.view {
        View::Now => "Twin · Now (last 28 days)",
        View::LongTerm => "Twin · Long-term",
    };
    let mut out = format!("{title}\n\n");
    tree(&twin.root, "", true, true, &mut out, &duration);

    let percent = |share: f64| format!("{:.0}%", share * 100.0);
    let list = |items: Vec<String>| if items.is_empty() { "—".to_string() } else { items.join(" · ") };
    out.push_str(&format!(
        "\nCategory share  {}\n",
        list(twin.category_shares.iter().map(|(c, s)| format!("{c} {}", percent(*s))).collect())
    ));
    out.push_str(&format!(
        "Content Types   {}\n",
        list(twin.content_type_shares.iter().map(|(c, s)| format!("{c} {}", percent(*s))).collect())
    ));
    out.push_str(&format!(
        "Task Intents    {}\n",
        list(twin.intent_shares.iter().map(|(i, s)| format!("{i} {}", percent(*s))).collect())
    ));
    out.push_str(&format!(
        "Activities      {}\n",
        list(twin.activity_time.iter().map(|(a, secs)| format!("{a} {}", duration(*secs))).collect())
    ));
    out.push_str(&format!(
        "Focus runs      median {}, longest {}, {} breaks\n",
        duration(twin.focus.median_run),
        duration(twin.focus.longest_run),
        twin.focus.breaks
    ));
    out.push_str(&format!(
        "Checks          {}{}\n",
        twin.checks.count,
        if twin.checks.sites.is_empty() {
            String::new()
        } else {
            format!(" ({})", twin.checks.sites.iter().take(3).map(|(s, n)| format!("{s} {n}")).collect::<Vec<_>>().join(", "))
        }
    ));
    out
}

fn tree(node: &Node, prefix: &str, last: bool, root: bool, out: &mut String, weigh: &dyn Fn(f64) -> String) {
    let branch = if root { "" } else if last { "└─ " } else { "├─ " };
    let label = format!("{prefix}{branch}{}", node.name);
    out.push_str(&format!("{label:<44} {:>7}  {} {:.2}\n", weigh(node.weight), heat(node.evidence), node.confidence()));
    let child_prefix = if root { String::new() } else { format!("{prefix}{}", if last { "   " } else { "│  " }) };
    // Facets like Authors can be long; show the strongest few.
    let shown = if root { node.children.len() } else { node.children.len().min(8) };
    for (index, child) in node.children.iter().take(shown).enumerate() {
        tree(child, &child_prefix, index + 1 == shown, false, out, weigh);
    }
}

/// Confidence as ten cells of heat.
fn heat(evidence: f64) -> String {
    let filled = (confidence(evidence) * 10.0).round() as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled))
}

fn duration(secs: f64) -> String {
    let secs = secs.round() as u64;
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
    }
}
