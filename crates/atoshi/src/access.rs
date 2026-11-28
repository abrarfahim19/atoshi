//! Gating every Agent answer: a valid Grant, or Atoshi's own prompt; then the
//! Ledger (ADR 0005).

use std::fs;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use atoshi_core::grants::{Grants, Scope};
use atoshi_core::ledger::{Entry, Ledger};
use serde_json::Value;

use crate::agent::{self, Agent};
use crate::consent::{self, Decision, Request};
use crate::{key, paths};

struct Access {
    grants: Grants,
    ledger: Ledger,
}

fn access() -> Result<&'static Mutex<Access>, String> {
    static ACCESS: OnceLock<Result<Mutex<Access>, String>> = OnceLock::new();
    ACCESS
        .get_or_init(|| {
            let key = key::store_key().map_err(|e| e.to_string())?;
            let (ledger, _) = Ledger::open(paths::data_dir().join("ledger.sealed"), &key).map_err(|e| e.to_string())?;
            let saved = fs::read_to_string(grants_file()).unwrap_or_default();
            let grants = Grants::with_always(saved.lines().filter_map(|line| {
                let (agent, what) = line.split_once('\t')?;
                Some((agent.to_string(), what.to_string()))
            }));
            Ok(Mutex::new(Access { grants, ledger }))
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn grants_file() -> std::path::PathBuf {
    paths::data_dir().join("grants.tsv")
}

/// Hands `answer` to `agent` if a Grant covers `what`, or if the user allows
/// it in Atoshi's prompt. Every outcome goes into the Ledger.
pub fn authorize(agent: &Agent, what: &str, purpose: &str, answer: Value) -> Result<Value, String> {
    let access = access()?;
    let now = SystemTime::now();
    let permitted = access.lock().map_err(|_| "access state poisoned")?.grants.permits(
        &agent.program,
        agent.pid,
        what,
        now,
        agent::alive,
    );
    let decision = if permitted {
        Decision::Allow(Scope::Once)
    } else {
        consent::ask(&Request { agent, what, purpose, answer: &answer })
    };
    let mut state = access.lock().map_err(|_| "access state poisoned")?;
    let given = match decision {
        Decision::Allow(scope) => {
            if !permitted {
                state.grants.grant(&agent.program, agent.pid, what, scope, now);
                if scope == Scope::Always {
                    save_always(&state.grants);
                }
            }
            Some(answer)
        }
        Decision::Deny => None,
    };
    let entry = Entry { at: now, agent: agent.program.clone(), what: what.to_string(), purpose: purpose.to_string(), answer: given.clone() };
    state.ledger.append(&entry).map_err(|e| format!("cannot write the Ledger: {e}"))?;
    given.ok_or_else(|| "The user declined to share this.".to_string())
}

fn save_always(grants: &Grants) {
    let lines: String = grants.always().map(|(agent, what)| format!("{agent}\t{what}\n")).collect();
    let _ = fs::write(grants_file(), lines);
}
