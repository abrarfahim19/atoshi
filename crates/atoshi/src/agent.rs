//! Who is asking. The app does not trust the name an Agent gives: it asks the
//! kernel which process is on the other end of the socket (our `atoshi mcp`
//! relay) and takes that process's parent, the program that launched it.

use std::collections::HashMap;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct Agent {
    pub pid: u32,
    /// The program's full path: what Grants are keyed on.
    pub program: String,
    /// A friendly name, e.g. "Claude Code".
    pub name: String,
    /// The code-signing authority, when the program is signed.
    pub signed_by: Option<String>,
}

/// True when the process at the other end of `stream` is this same `atoshi` binary.
pub fn is_own_binary(stream: &UnixStream) -> bool {
    same_own_binary(stream).is_some()
}

fn same_own_binary(stream: &UnixStream) -> Option<u32> {
    let peer = peer_pid(stream)?;
    let peer_path = clean_exe_path(&program_path(peer)?);
    let own_raw = std::env::current_exe().ok()?;
    let own_clean = clean_exe_path(&own_raw.display().to_string());
    let matches = match (PathBuf::from(&peer_path).canonicalize(), PathBuf::from(&own_clean).canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => peer_path == own_clean,
    };
    matches.then_some(peer)
}

fn clean_exe_path(raw: &str) -> String {
    raw.strip_suffix(" (deleted)").unwrap_or(raw).to_string()
}

/// The Agent behind a relay connection, if the peer is our own relay.
pub fn behind(stream: &UnixStream) -> Option<Agent> {
    let relay = same_own_binary(stream)?;
    let pid = parent_pid(relay)?;
    let program = clean_exe_path(&program_path(pid)?);
    let name = friendly_name(&program);
    let signed_by = signer(&program);
    Some(Agent { pid, program, name, signed_by })
}

/// Whether a process is still running.
pub fn alive(pid: u32) -> bool {
    probe_process_alive(pid)
}

fn probe_process_alive(pid: u32) -> bool {
    let Ok(raw_pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if raw_pid <= 0 {
        return false;
    }
    // SAFETY: `raw_pid` is strictly positive (`> 0`), so signal `0` probes only that single process
    // (never `0` or `-1` process groups) without delivering a signal.
    let result = unsafe { libc::kill(raw_pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn friendly_name(program: &str) -> String {
    let file = program.rsplit('/').next().unwrap_or(program);
    match file {
        "claude" => "Claude Code".into(),
        "Claude" => "Claude Desktop".into(),
        "codex" => "Codex".into(),
        "gemini" => "Gemini CLI".into(),
        other => other.into(),
    }
}

/// Where an answer goes once the Agent has it, as plainly as Atoshi can tell.
pub fn destination(agent: &Agent) -> String {
    let signer = agent.signed_by.as_deref().unwrap_or_default();
    for (company, service) in [("Anthropic", "Anthropic"), ("OpenAI", "OpenAI"), ("Google", "Google")] {
        if signer.contains(company) {
            return format!("{} sends answers to {service} as part of your conversation.", agent.name);
        }
    }
    format!("{} may send answers to its provider's servers.", agent.name)
}

#[cfg(target_os = "macos")]
fn peer_pid(stream: &UnixStream) -> Option<u32> {
    const SOL_LOCAL: libc::c_int = 0;
    const LOCAL_PEERPID: libc::c_int = 2;
    let mut pid: libc::pid_t = 0;
    let expected = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    let mut length = expected;
    // SAFETY: `stream` owns a valid open fd, and `pid` / `length` match `size_of::<pid_t>()`.
    let result = unsafe {
        libc::getsockopt(stream.as_raw_fd(), SOL_LOCAL, LOCAL_PEERPID, (&raw mut pid).cast(), &mut length)
    };
    (result == 0 && length == expected && pid > 0).then(|| u32::try_from(pid).ok()).flatten()
}

#[cfg(target_os = "linux")]
fn peer_pid(stream: &UnixStream) -> Option<u32> {
    // SAFETY: `libc::ucred` is a plain-old-data C struct of three integers (`pid`, `uid`, `gid`).
    let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
    let expected = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let mut length = expected;
    // SAFETY: `stream` owns a valid open fd, and `credentials` / `length` match `size_of::<ucred>()`.
    let result = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut credentials).cast(), &mut length)
    };
    (result == 0 && length == expected && credentials.pid > 0)
        .then(|| u32::try_from(credentials.pid).ok())
        .flatten()
}

#[cfg(target_os = "macos")]
fn parent_pid(pid: u32) -> Option<u32> {
    let raw_pid = libc::c_int::try_from(pid).ok().filter(|&p| p > 0)?;
    // SAFETY: `proc_bsdinfo` is a plain-old-data C struct filled by `proc_pidinfo`.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let read = unsafe { libc::proc_pidinfo(raw_pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (read == size && info.pbi_ppid > 0).then_some(info.pbi_ppid)
}

#[cfg(target_os = "linux")]
fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(target_os = "macos")]
fn program_path(pid: u32) -> Option<String> {
    let raw_pid = libc::c_int::try_from(pid).ok().filter(|&p| p > 0)?;
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let cap = u32::try_from(buffer.len()).ok()?;
    // SAFETY: `buffer` has `cap` writable bytes matching `PROC_PIDPATHINFO_MAXSIZE`.
    let length = unsafe { libc::proc_pidpath(raw_pid, buffer.as_mut_ptr().cast(), cap) };
    let len = usize::try_from(length).ok().filter(|&n| n > 0 && n <= buffer.len())?;
    Some(String::from_utf8_lossy(&buffer[..len]).into_owned())
}

#[cfg(target_os = "linux")]
fn program_path(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|path| path.display().to_string())
}

/// The first code-signing authority of a program, cached per path.
fn signer(program: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(known) = cache.lock().ok()?.get(program) {
        return known.clone();
    }
    let found = read_signer(program);
    cache.lock().ok()?.insert(program.to_string(), found.clone());
    found
}

#[cfg(target_os = "macos")]
fn read_signer(program: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/bin/codesign").args(["-dvv", program]).output().ok()?;
    let text = String::from_utf8_lossy(&output.stderr);
    let authority = text.lines().find_map(|line| line.strip_prefix("Authority="))?;
    let authority = authority.strip_prefix("Developer ID Application: ").unwrap_or(authority);
    Some(authority.split(" (").next().unwrap_or(authority).to_string())
}

#[cfg(target_os = "linux")]
fn read_signer(_program: &str) -> Option<String> {
    None
}
