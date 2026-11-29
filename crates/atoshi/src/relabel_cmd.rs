//! `atoshi relabel [--backend auto|distil|gemini]`: zero-manual-work retroactive
//! classification of `Unclassified` apps and domains in the Twin.
//!
//! 1. Applies built-in `data/*.tsv` + existing `learned-labels.tsv` rules.
//! 2. Deduplicates any remaining `Unclassified` apps/domains and classifies each
//!    once via the active Decision Model (`Qwen3-0.6B` offline or `gemini-decision-1`),
//!    persisting learned mappings to `<data_dir>/learned-labels.tsv` without altering
//!    append-only `.sealed` Episode files.

use std::collections::BTreeMap;
use std::process::ExitCode;

use atoshi_core::decision::decide_unknown_category;
use atoshi_core::labels::is_system_idle_app;
use atoshi_core::{Category, Episode, EpisodeKind, Record};

use crate::backends::{ActiveDecider, BackendMode};
use crate::data;

pub fn run(args: &[String]) -> ExitCode {
    let mut override_mode: Option<BackendMode> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--backend" | "-b" => {
                let Some(val) = args.get(i + 1).and_then(|v| BackendMode::parse(v)) else {
                    eprintln!("usage: atoshi relabel [--backend auto|distil|gemini]");
                    return ExitCode::from(2);
                };
                override_mode = Some(val);
                i += 2;
            }
            "-h" | "--help" => {
                println!("usage: atoshi relabel [--backend auto|distil|gemini]");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("atoshi relabel: unknown argument `{other}`");
                return ExitCode::from(2);
            }
        }
    }

    let mut records = match crate::key::store_key()
        .map_err(|e| e.to_string())
        .and_then(|k| atoshi_core::Store::open(crate::paths::data_dir().join("episodes"), &k).and_then(|s| s.read_all()).map_err(|e| e.to_string()))
    {
        Ok(r) => r,
        Err(err) => {
            eprintln!("atoshi relabel: {err}");
            return ExitCode::FAILURE;
        }
    };

    let count_unclassified = |recs: &[Record]| -> (usize, f64) {
        let mut n = 0usize;
        let mut secs = 0.0f64;
        for r in recs {
            match &r.episode.kind {
                EpisodeKind::Break => continue,
                EpisodeKind::Active(p) if is_system_idle_app(&p.app_id, &p.app_name) => continue,
                EpisodeKind::Active(_) => {}
            }
            if r.label.category == Category::Unclassified {
                n += 1;
                secs += r.episode.metrics.attended.as_secs_f64();
            }
        }
        (n, secs)
    };

    let raw_before = count_unclassified(&records);
    let system_idle_dropped = records
        .iter()
        .filter(|r| matches!(&r.episode.kind, EpisodeKind::Active(p) if is_system_idle_app(&p.app_id, &p.app_name)))
        .count();

    data::enrich_records(&mut records);
    let after_rules = count_unclassified(&records);

    // Deduplicate remaining Unclassified items by place_cache_key so we invoke the SLM once per unique app/site.
    let mut unique: BTreeMap<String, Episode> = BTreeMap::new();
    for r in &records {
        if r.label.category == Category::Unclassified
            && let Some(k) = data::place_cache_key(&r.episode.kind)
        {
            unique.entry(k).or_insert_with(|| r.episode.clone());
        }
    }

    let decider = ActiveDecider::current(override_mode);
    let mut learned_now = Vec::new();
    if !unique.is_empty() && matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) {
        for (k, sample_ep) in &unique {
            let base_label = data::labels().label(&sample_ep.kind);
            if let Some((cat, prob)) = decide_unknown_category(&decider, sample_ep, base_label, decider.is_cloud())
                && cat != Category::Unclassified
                && prob >= 0.40
            {
                data::record_learned(&sample_ep.kind, cat);
                learned_now.push((k.clone(), cat, prob));
            }
        }
        data::enrich_records(&mut records);
    }

    let final_unclass = count_unclassified(&records);
    let total_active_secs: f64 = records
        .iter()
        .filter(|r| match &r.episode.kind {
            EpisodeKind::Break => false,
            EpisodeKind::Active(p) => !is_system_idle_app(&p.app_id, &p.app_name),
        })
        .map(|r| r.episode.metrics.attended.as_secs_f64())
        .sum::<f64>()
        .max(1.0);

    println!("Atoshi Relabel Summary");
    println!("  OS lock-screen noise filtered : {system_idle_dropped} Episodes (loginwindow / ScreenSaver)");
    println!(
        "  Raw Unclassified (active)     : {} Episodes ({:.1}m · {:.1}%)",
        raw_before.0,
        raw_before.1 / 60.0,
        raw_before.1 / total_active_secs * 100.0
    );
    println!(
        "  After TSV + learned cache     : {} Episodes ({:.1}m · {:.1}%)",
        after_rules.0,
        after_rules.1 / 60.0,
        after_rules.1 / total_active_secs * 100.0
    );
    if !learned_now.is_empty() {
        println!("  Newly learned via {}:", decider.resolved.name());
        for (k, cat, prob) in &learned_now {
            println!("    - {k:<34} → {:<14} ({:.0}%)", cat.name(), prob * 100.0);
        }
    } else if !unique.is_empty() && !matches!(decider.resolved, BackendMode::Distil | BackendMode::Gemini) {
        println!(
            "  Note: {} unique unknown item(s) remain; start `./distil/scripts/serve_offline.sh` and re-run `atoshi relabel` to auto-classify them with Qwen3-0.6B.",
            unique.len()
        );
    }
    println!(
        "  Final Unclassified            : {} Episodes ({:.1}m · {:.1}%)",
        final_unclass.0,
        final_unclass.1 / 60.0,
        final_unclass.1 / total_active_secs * 100.0
    );
    ExitCode::SUCCESS
}
