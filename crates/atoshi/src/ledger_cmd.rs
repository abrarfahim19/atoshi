//! `atoshi ledger`: every answer each Agent has received, checked against the
//! hash chain as it is read.

use std::process::ExitCode;

use atoshi_core::ledger::Ledger;

use crate::{key, paths, show};

pub fn run() -> ExitCode {
    let opened = key::store_key().and_then(|key| Ledger::open(paths::data_dir().join("ledger.sealed"), &key));
    let entries = match opened {
        Ok((_, entries)) => entries,
        Err(error) => {
            eprintln!("atoshi ledger: {error}");
            return ExitCode::FAILURE;
        }
    };
    if entries.is_empty() {
        println!("No Agent has asked yet.");
    }
    for entry in entries {
        let outcome = match &entry.answer {
            Some(answer) => format!("answered {answer}"),
            None => "denied".to_string(),
        };
        println!("{}  {}  {}  ({})\n    {outcome}", show::clock(entry.at), entry.agent, entry.what, entry.purpose);
    }
    ExitCode::SUCCESS
}
