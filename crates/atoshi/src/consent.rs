//! Atoshi's own permission prompt: who is asking, for what, why, where the
//! answer goes, and the exact answer. Never shown through the Agent's UI.

use atoshi_core::grants::Scope;
use serde_json::Value;

use crate::agent::{self, Agent};

pub struct Request<'a> {
    pub agent: &'a Agent,
    pub what: &'a str,
    pub purpose: &'a str,
    pub answer: &'a Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow(Scope),
    Deny,
}

/// Shows the prompt and waits for the user. Debug builds honour
/// `ATOSHI_TEST_DECISION` (once, session, today, always, deny) for tests.
pub fn ask(request: &Request) -> Decision {
    if cfg!(debug_assertions)
        && let Ok(decision) = std::env::var("ATOSHI_TEST_DECISION")
    {
        return match decision.as_str() {
            "once" => Decision::Allow(Scope::Once),
            "session" => Decision::Allow(Scope::Session),
            "today" => Decision::Allow(Scope::Today),
            "always" => Decision::Allow(Scope::Always),
            _ => Decision::Deny,
        };
    }
    show(request)
}

fn title(request: &Request) -> String {
    let wants = match request.what.split(':').collect::<Vec<_>>()[..] {
        ["ask"] => "ask your Twin to choose for it".to_string(),
        ["read", part, level] => format!("read your {} ({level})", part.replace('_', " ")),
        _ => request.what.to_string(),
    };
    format!("{} wants to {wants}", request.agent.name)
}

fn details(request: &Request) -> String {
    let signed = match &request.agent.signed_by {
        Some(signer) => format!("signed by {signer}"),
        None => "not signed: unverified".to_string(),
    };
    let mut answer = serde_json::to_string_pretty(request.answer).unwrap_or_default();
    if answer.chars().count() > 700 {
        answer = answer.chars().take(700).collect::<String>() + "\n…";
    }
    format!(
        "Program: {} ({signed})\nWhy: {}\nWhere it goes: {}\n\nIt will receive exactly:\n{answer}",
        request.agent.program,
        if request.purpose.is_empty() { "not given" } else { request.purpose },
        agent::destination(request.agent),
    )
}

#[cfg(target_os = "macos")]
fn show(request: &Request) -> Decision {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
    use objc2_foundation::NSString;

    let (title, details) = (title(request), details(request));
    let (send, receive) = std::sync::mpsc::channel();
    dispatch2::DispatchQueue::main().exec_sync(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&title));
        alert.setInformativeText(&NSString::from_str(&details));
        for button in ["Allow once", "Allow this session", "Allow today", "Always allow", "Deny"] {
            alert.addButtonWithTitle(&NSString::from_str(button));
        }
        NSApplication::sharedApplication(mtm).activate();
        let choice = alert.runModal() - NSAlertFirstButtonReturn;
        let _ = send.send(choice);
    });
    match receive.recv() {
        Ok(0) => Decision::Allow(Scope::Once),
        Ok(1) => Decision::Allow(Scope::Session),
        Ok(2) => Decision::Allow(Scope::Today),
        Ok(3) => Decision::Allow(Scope::Always),
        _ => Decision::Deny,
    }
}

/// No prompt UI on this platform yet: deny, so nothing leaves without consent.
#[cfg(not(target_os = "macos"))]
fn show(_request: &Request) -> Decision {
    Decision::Deny
}
