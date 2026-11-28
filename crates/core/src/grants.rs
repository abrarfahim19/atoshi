//! Grants: the user's permission for one Agent to use one part of the Twin,
//! at one level, for a limited time (ADR 0005). Agents are identified by the
//! program that launched `atoshi mcp`, never by the name they give themselves.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::store::day_number;

/// Answers an Agent may receive per day before the user is asked again.
pub const DAILY_BUDGET: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// This one answer.
    Once,
    /// Until the Agent's process exits.
    Session,
    /// Until midnight (UTC).
    Today,
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// The Agent's program path.
    pub agent: String,
    /// What it may use, e.g. `ask` or `read:taste:coarse`.
    pub what: String,
    pub scope: Scope,
    /// The Agent's process, for `Session`.
    pub pid: u32,
    /// The UTC day it was given, for `Today`.
    pub day: i64,
}

#[derive(Default)]
pub struct Grants {
    grants: Vec<Grant>,
    /// Answers given per (Agent, day) since the last prompt.
    used: HashMap<(String, i64), u32>,
}

impl Grants {
    /// Grants kept across restarts: only `Always` ones.
    pub fn with_always(saved: impl IntoIterator<Item = (String, String)>) -> Self {
        let grants = saved
            .into_iter()
            .map(|(agent, what)| Grant { agent, what, scope: Scope::Always, pid: 0, day: 0 })
            .collect();
        Self { grants, used: HashMap::new() }
    }

    pub fn always(&self) -> impl Iterator<Item = (&str, &str)> {
        self.grants.iter().filter(|g| g.scope == Scope::Always).map(|g| (g.agent.as_str(), g.what.as_str()))
    }

    /// Whether `agent` (running as `pid`) may get `what` now without asking.
    /// Counts the answer against the daily budget when it may.
    pub fn permits(&mut self, agent: &str, pid: u32, what: &str, now: SystemTime, alive: impl Fn(u32) -> bool) -> bool {
        let today = day_number(now);
        self.grants.retain(|g| match g.scope {
            Scope::Once => false,
            Scope::Session => alive(g.pid),
            Scope::Today => g.day == today,
            Scope::Always => true,
        });
        let granted = self
            .grants
            .iter()
            .any(|g| g.agent == agent && g.what == what && (g.scope != Scope::Session || g.pid == pid));
        if !granted {
            return false;
        }
        let used = self.used.entry((agent.to_string(), today)).or_default();
        if *used >= DAILY_BUDGET {
            return false;
        }
        *used += 1;
        true
    }

    /// Records the user's answer to a prompt; a fresh Grant renews the daily budget.
    pub fn grant(&mut self, agent: &str, pid: u32, what: &str, scope: Scope, now: SystemTime) {
        let day = day_number(now);
        self.used.insert((agent.to_string(), day), 1);
        if scope != Scope::Once {
            self.grants.retain(|g| !(g.agent == agent && g.what == what));
            self.grants.push(Grant { agent: agent.to_string(), what: what.to_string(), scope, pid, day });
        }
    }

    pub fn revoke(&mut self, agent: &str) {
        self.grants.retain(|g| g.agent != agent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    const CLAUDE: &str = "/usr/local/bin/claude";

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn nothing_is_permitted_by_default() {
        assert!(!Grants::default().permits(CLAUDE, 1, "ask", at(0), |_| true));
    }

    #[test]
    fn once_is_used_up_by_the_answer_it_was_given_for() {
        let mut grants = Grants::default();
        grants.grant(CLAUDE, 1, "ask", Scope::Once, at(0));
        assert!(!grants.permits(CLAUDE, 1, "ask", at(1), |_| true));
    }

    #[test]
    fn a_session_grant_ends_when_the_agent_exits() {
        let mut grants = Grants::default();
        grants.grant(CLAUDE, 42, "ask", Scope::Session, at(0));
        assert!(grants.permits(CLAUDE, 42, "ask", at(1), |_| true));
        assert!(!grants.permits(CLAUDE, 42, "ask", at(2), |_| false));
    }

    #[test]
    fn a_grant_covers_only_what_was_granted() {
        let mut grants = Grants::default();
        grants.grant(CLAUDE, 1, "read:taste:coarse", Scope::Today, at(0));
        assert!(!grants.permits(CLAUDE, 1, "read:taste:detailed", at(1), |_| true));
        assert!(!grants.permits("/opt/other-agent", 1, "read:taste:coarse", at(1), |_| true));
    }

    #[test]
    fn today_ends_at_midnight() {
        let mut grants = Grants::default();
        grants.grant(CLAUDE, 1, "ask", Scope::Today, at(100));
        assert!(grants.permits(CLAUDE, 1, "ask", at(200), |_| true));
        assert!(!grants.permits(CLAUDE, 1, "ask", at(86_400 + 5), |_| true));
    }

    #[test]
    fn the_thirty_first_answer_in_a_day_asks_again() {
        let mut grants = Grants::default();
        grants.grant(CLAUDE, 1, "ask", Scope::Always, at(0));
        let permitted = (0..DAILY_BUDGET + 1).filter(|_| grants.permits(CLAUDE, 1, "ask", at(10), |_| true)).count();
        // The prompt's own answer counted as the first.
        assert_eq!(permitted as u32, DAILY_BUDGET - 1);
        grants.grant(CLAUDE, 1, "ask", Scope::Always, at(20));
        assert!(grants.permits(CLAUDE, 1, "ask", at(30), |_| true));
    }
}
