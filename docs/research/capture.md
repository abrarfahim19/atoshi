# Capture: Sensors for browsing and system commands

_Research note, 2026-11-26. Vocabulary from [GLOSSARY.md](../../GLOSSARY.md) and [plan.md](../../plan.md): Signal, Sensor, Episode, Metric, Pause, Clip, Backfill, Agent. Primary sources only. **Not verified** marks what I could not confirm at the source. **(demo Mac)** marks facts I read on the demo machine itself (macOS 26.6.1, Brave 1.99.57)._

## 1. Summary

- **Every Sensor can be push-driven.** Push sources: NSWorkspace activation, AXObserver, Hyprland socket2, ext-idle-notify, ext-data-control, the native-messaging port, and zsh hooks. Idle, display-awake and Clip still need reads, but at a low rate, and they can ride on a push (focus change, Episode end). Nothing needs a timer faster than every few seconds.
- **Browser Sensor:** one MV3 extension in plain JS using `tabs`, `webNavigation` and `nativeMessaging`, plus `history` for Backfill. A `connectNative()` port keeps the Chrome service worker alive (Chrome 105+), so one long-lived port does two jobs: it carries Signals and keeps the worker running. Brave uses the Chromium layout under `BraveSoftware/Brave-Browser` (demo Mac). Firefox runs the same JS as an event page. Safari needs an Xcode app wrapper, so skip it for the demo.
- **chrome.idle adds nothing on macOS.** Chromium computes it with the same `CGEventSourceSecondsSinceLastEventType` call the OS Sensor would make ([idle_mac.mm](https://chromium.googlesource.com/chromium/src/+/main/ui/base/idle/idle_mac.mm)). Keep idle in the OS Sensor.
- **Input Metrics without an event tap:** `CGEventSourceCounterForEventType` returns window-server event counts. Apple says they exist "for applications that monitor user activity" ([Apple](https://developer.apple.com/documentation/coregraphics/cgeventsource/counterforeventtype(_:eventtype:))). Read them at Episode boundaries, which costs zero wakeups. Use a listen-only tap only as a fallback.
- **Commands:** a zsh `preexec`/`precmd` hook writes `program exit ms` to one Unix socket that each shell opens once (`zsocket`). There is no fork per command, whereas atuin forks twice. Arguments never leave the shell.
- **Clip:** watch `changeCount` and the type list only; never read the contents. Apple announced pasteboard-read alerts in April 2025. Whether macOS 26.6.1 enforces them is **not verified**; macOS 27.2 removed the developer-preview switch (§7).
- **Budget (our proposal):** capture ≤ 15 MB RSS, ≤ 0.2 % average CPU while active, < 0.2 wakeups/s while the user is idle, and zero process spawns per Signal.

## 2. Sensor table

| Sensor → Signal | macOS API · permission | Linux (Hyprland) | Rust crate | Cost |
|---|---|---|---|---|
| **App focus** | `NSWorkspace.didActivateApplicationNotification`, only on `NSWorkspace.shared.notificationCenter`; userInfo → `NSRunningApplication` ([Apple](https://developer.apple.com/documentation/appkit/nsworkspace/didactivateapplicationnotification)) · none | socket2 `activewindow>>CLASS,TITLE`, `activewindowv2>>ADDRESS` ([wiki](https://github.com/hyprwm/hyprland-wiki/blob/main/content/ipc/_index.md)) | `objc2-app-kit` 0.3 · std `UnixStream` (or [`hyprland`](https://docs.rs/hyprland/latest/hyprland/data/struct.Client.html), whose `Client` has `pid`) | push |
| **Window title** | `AXObserverCreate` + [`kAXFocusedWindowChangedNotification`](https://developer.apple.com/documentation/applicationservices/kaxfocusedwindowchangednotification), [`kAXTitleChangedNotification`](https://developer.apple.com/documentation/applicationservices/kaxtitlechangednotification); check with [`AXIsProcessTrustedWithOptions`](https://developer.apple.com/documentation/applicationservices/1459186-axisprocesstrustedwithoptions) · Accessibility ([Apple](https://support.apple.com/guide/mac-help/allow-accessibility-apps-to-access-your-mac-mh43185/mac)) | socket2 `windowtitlev2>>ADDRESS,TITLE` | [`objc2-application-services`](https://docs.rs/objc2-application-services) (exposes `AXObserverCreate`, `AXObserverAddNotification`, `AXUIElementCreateApplication`) | push; debounce |
| **Tab, URL, title, page Metrics** | browser extension (§3) | same extension | std only; `serde_json` optional | push |
| **Idle** | `CGEventSourceSecondsSinceLastEventType` ([Apple](https://developer.apple.com/documentation/coregraphics/cgeventsource/secondssincelasteventtype(_:eventtype:))) · no permission documented; Chrome calls it silently, but this is **not verified** for an unsigned app | [ext-idle-notify-v1](https://wayland.app/protocols/ext-idle-notify-v1) `get_idle_notification(timeout, seat)` → `idled`/`resumed`; Hyprland listed | `objc2-core-graphics` · `wayland-client` + `wayland-protocols` | macOS: one read per coalesced 5 s tick, only while active; Linux: push |
| **Input counts** (Metric) | `CGEventSourceCounterForEventType` for keyDown, scrollWheel, mouseDown and mouseMoved · permission **not verified**. Fallback: listen-only tap ([`listenOnly`](https://developer.apple.com/documentation/coregraphics/cgeventtapoptions/listenonly)) + Input Monitoring via [`CGPreflightListenEventAccess`](https://developer.apple.com/documentation/coregraphics/cgpreflightlisteneventaccess())/[`CGRequestListenEventAccess`](https://developer.apple.com/documentation/coregraphics/cgrequestlisteneventaccess()) (macOS 10.15+) | evdev `/dev/input/event*`; udev sets `GROUP="input"` ([systemd](https://github.com/systemd/systemd/blob/main/rules.d/50-udev-default.rules.in)); count only, drop keycodes | `objc2-core-graphics` (has all four functions) · `evdev` 0.13 | counters: zero wakeups; a tap wakes the process on every event, so never tap mouseMoved |
| **Display awake** (video or call) | `IOPMCopyAssertionsStatus`, or `IOPMCopyAssertionsByProcess` keyed by pid ([IOPMLib.h](https://github.com/apple-oss-distributions/IOKitUser/blob/main/pwr_mgt.subproj/IOPMLib.h)) · none known. Blink takes a "Video Wake Lock" `kPreventDisplaySleep` for a playing, visible video ([source](https://chromium.googlesource.com/chromium/src/+/main/third_party/blink/renderer/core/html/media/video_wake_lock.cc)), which maps to `NoDisplaySleepAssertion` ([source](https://chromium.googlesource.com/chromium/src/+/main/services/device/wake_lock/power_save_blocker/power_save_blocker_mac.cc)). Audio alone gets `kPreventAppSuspension` ([source](https://chromium.googlesource.com/chromium/src/+/main/content/browser/media/media_web_contents_observer.cc)) | idle-notify v2 `get_input_idle_notification` ignores inhibitors, v1 respects them. If input-idle fires and v1 does not, some inhibitor is active (our inference, **not verified** on Hyprland) | `objc2-io-kit` (has both functions) | one call when idle starts, then once a minute while idle; I found no change notification in the public headers |
| **Clip** | `NSPasteboard.general.changeCount` (no change notification; the docs describe comparing counts, [Apple](https://developer.apple.com/documentation/appkit/nspasteboard/changecount)) + `types`. Skip `org.nspasteboard.ConcealedType`, `TransientType` and `AutoGeneratedType` ([nspasteboard.org](http://nspasteboard.org/)) · see §7 | [ext-data-control-v1](https://wayland.app/protocols/ext-data-control-v1): `data_offer` + `offer(mime)` + `selection`, so the type is known without reading; "privileged client"; Hyprland listed | `objc2-app-kit` · `wayland-protocols` | read on focus change, plus every ~3 s while active |
| **Command** | zsh hook → Unix socket (§4) · none | same | std `UnixListener` | per command, no fork |
| **Process tree** | `proc_pidinfo(pid, PROC_PIDTBSDINFO)` → `pbi_ppid`, `pbi_comm` ([libproc.h](https://github.com/apple-oss-distributions/xnu/blob/main/libsyscall/wrappers/libproc/libproc.h), [proc_info.h](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/proc_info.h)) | `/proc/<pid>/stat`; Hyprland `Client.pid` | `libproc` 0.15 or raw `libc` | on demand |
| **Exec trace** (optional, Linux only) | none: Endpoint Security is a system extension, which the no-kernel rule excludes | Aya on tracepoint `sched_process_exec` ([sched.h](https://github.com/torvalds/linux/blob/master/include/trace/events/sched.h)); needs CAP_BPF + CAP_PERFMON, Linux 5.8+ ([capabilities(7)](https://man7.org/linux/man-pages/man7/capabilities.7.html)). Or cn_proc `PROC_EVENT_EXEC`: current kernels let non-root bind to `CN_IDX_PROC` ([connector.c](https://github.com/torvalds/linux/blob/master/drivers/connector/connector.c)), init namespaces only ([cn_proc.c](https://github.com/torvalds/linux/blob/master/drivers/connector/cn_proc.c)); gives a pid only | `aya` 0.16 · `libc` netlink | per exec; noisy (every build child) |

Crate versions are from crates.io on 2026-11-26. The `objc2-*` framework crates gate almost every dependency behind optional features ([docs.rs](https://docs.rs/objc2-app-kit)), so build with `default-features = false` and enable only the headers you use. Servo's `core-graphics` 0.25 also has `CGEventTapOptions::ListenOnly`, but it would be a second binding family next to objc2.

## 3. Browser extension Sensor (MV3, plain JS)

**Signals and their APIs**
- **Focus:** `tabs.onActivated {tabId, windowId}`. `tabs.onUpdated` changeInfo carries `url`, `title`, `status` and `audible`. `Tab.audible` means "produced sound over the past couple of seconds" ([tabs](https://developer.chrome.com/docs/extensions/reference/api/tabs)). `windows.onFocusChanged` returns `WINDOW_ID_NONE` when every browser window loses focus; "on some Linux window managers" it is sent before every window switch, so debounce it ([windows](https://developer.chrome.com/docs/extensions/reference/api/windows)).
- **URL and title access:** the `tabs` permission (or host permissions) is what exposes `url`, `pendingUrl`, `title` and `favIconUrl` ([tabs](https://developer.chrome.com/docs/extensions/reference/api/tabs)).
- **How the user arrived:** `webNavigation.onCommitted`, `onHistoryStateUpdated` (SPA `pushState`) and `onReferenceFragmentUpdated` carry a `transitionType` (link, typed, auto_bookmark, generated, start_page, form_submit, reload, keyword…) plus qualifiers (`client_redirect`, `server_redirect`, `forward_back`, `from_address_bar`). Keep `frameId 0` only ([webNavigation](https://developer.chrome.com/docs/extensions/reference/api/webNavigation)). This feeds "Feed vs chosen" and collapses reloads and redirects (browsing-meaning #6 and pitfall 8).
- **Idle:** `chrome.idle` ("locked" too). Default interval 60 s, minimum 15 s ([Chrome](https://developer.chrome.com/docs/extensions/reference/api/idle), [MDN](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/idle/setDetectionInterval)). It is redundant with the OS Sensor (§1), so don't request it.
- **Content-script Metrics:** `og:type` ([ogp.me](https://ogp.me/)), JSON-LD `@type`, word count, maximum scroll depth, `<video>` play/pause, and `document.visibilityState`. Count words with `textContent`, not `innerText`: `innerText` "is aware of the rendered appearance of text" ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/HTMLElement/innerText)), which costs layout work (our inference).
- **Keep the content script light:** use `run_at: document_idle` (the default, "optimized for page load speed") and the top frame only (`all_frames` defaults to false) ([content scripts](https://developer.chrome.com/docs/extensions/develop/concepts/content-scripts)). Beyond that, our rules: no timers, no document-wide MutationObserver, a passive scroll listener that only updates a max value, and one summary message on `visibilitychange`/`pagehide`.

**Service-worker lifetime** ([lifecycle](https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle))
- The worker is killed after 30 s without events or API calls, or when a single request runs longer than 5 min.
- Chrome 105+: "Connecting to a native messaging host using `connectNative()` will keep a service worker alive."
- Chrome 110+: extension API calls also reset the timer.
- So open the port on startup, and on `onDisconnect` reconnect from the next tab event.
- Firefox has no background service worker. Declare both `"scripts"` and `"service_worker"` in `background` and Firefox runs an event page ([MDN](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/manifest.json/background)).

**Native messaging** ([Chrome](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging), [MDN](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging))
- **Host manifest fields:** `{name, description, path, type: "stdio", allowed_origins: ["chrome-extension://<ID>/"]}`. Firefox uses `allowed_extensions: ["<gecko id>"]` instead and requires `browser_specific_settings.gecko.id`. `name` allows only lowercase letters, digits, `_` and `.`. Firefox requires an absolute `path` on macOS and Linux ([MDN manifests](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_manifests)).
- **Framing:** UTF-8 JSON preceded by a 32-bit length in native byte order.
- **Size limits:** host → browser 1 MB; browser → host 64 MiB in Chrome, 4 GB in Firefox.
- **Process lifetime:** `connectNative` starts the host and keeps it running until the port closes. `sendNativeMessage` spawns a host per message, so never use it.
- **stdout carries only protocol frames;** logs go to stderr.
- **Launch arguments:** Chrome passes the caller origin; Firefox passes the manifest path and the extension id. `path` cannot carry arguments, so `atoshi native-host` should be a tiny binary or symlink that detects host mode from argv (our design). It relays stdio ↔ the core's local socket, the same pattern as `atoshi mcp`.

| Browser | macOS user-level manifest dir | Linux user-level manifest dir |
|---|---|---|
| Chrome | `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/` | `~/.config/google-chrome/NativeMessagingHosts/` |
| Chromium | `~/Library/Application Support/Chromium/NativeMessagingHosts/` | `~/.config/chromium/NativeMessagingHosts/` |
| **Brave** | `~/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts/` | `~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/` |
| Firefox | `~/Library/Application Support/Mozilla/NativeMessagingHosts/` | `~/.mozilla/native-messaging-hosts/` |

- **Where the Brave rows come from:** Chromium's user-level directory is `<user-data-dir>/NativeMessagingHosts` ([chrome_paths.cc](https://chromium.googlesource.com/chromium/src/+/main/chrome/common/chrome_paths.cc)). On macOS the user-data dir comes from `CrProductDirName` in Info.plist ([chrome_paths_mac.mm](https://chromium.googlesource.com/chromium/src/+/main/chrome/common/chrome_paths_mac.mm)), and Brave's value is `BraveSoftware/Brave-Browser` (demo Mac). On Linux it is `$XDG_CONFIG_HOME/BraveSoftware/Brave-Browser` ([brave-core](https://github.com/brave/brave-core/blob/master/chromium_src/chrome/common/chrome_paths_linux.cc)).
- **Install to Chrome's directory as well:** a 2019 report says Brave on macOS read only Chrome's directory ([brave#5074](https://github.com/brave/brave-browser/issues/5074); **not re-verified**).

**Backfill**
- **Extension API:** `history.search({text:'', startTime, maxResults})` returns `HistoryItem {url, title, lastVisitTime, visitCount, typedCount}`. If omitted, `startTime` defaults to 24 h ago and `maxResults` to 100. `getVisits(url)` returns `VisitItem {visitId, visitTime, referringVisitId, transition, isLocal}`. There is **no visit duration** ([history](https://developer.chrome.com/docs/extensions/reference/api/history)).
- **Brave's `History` SQLite:** it does have `visits.visit_duration` ([visit_database.cc](https://chromium.googlesource.com/chromium/src/+/main/components/history/core/browser/visit_database.cc)). It measures open-to-close time and "includes both active and inactive time" ([history_types.h](https://chromium.googlesource.com/chromium/src/+/main/components/history/core/browser/history_types.h)), so it is an upper bound, not attended dwell.
- **Read the DB only while Brave is closed:** Chromium databases default to exclusive locking ([sql/database.h](https://chromium.googlesource.com/chromium/src/+/main/sql/database.h)). Copy `Default/History` then, or use the API.
- **Firefox:** `places.sqlite` has no duration field (**not verified**).

**Dev loading and permissions**
- **Brave:** `brave://extensions` → Developer mode → Load unpacked. Pin the extension ID with the manifest `"key"` field so `allowed_origins` stays stable ([key](https://developer.chrome.com/docs/extensions/reference/manifest/key)).
- **Firefox:** `about:debugging` → Load Temporary Add-on; it lasts until restart ([Extension Workshop](https://extensionworkshop.com/documentation/develop/temporary-installation-in-firefox/)).
- **Safari: skip for the demo.** A Safari web extension ships inside an app built with Xcode. Native messages reach only the containing app's extension, and content scripts cannot send them ([Apple](https://developer.apple.com/documentation/safariservices/messaging-between-the-app-and-javascript-in-a-safari-web-extension)).
- **Permission warnings** ([list](https://developer.chrome.com/docs/extensions/reference/permissions-list)):
  - `tabs` and `webNavigation`: "Read your browsing history".
  - `nativeMessaging`: "Communicate with cooperating native applications".
  - `history`: "Read and change your browsing history on all signed-in devices". Make it optional and request it only for Backfill.
  - `idle`, `storage` and `alarms`: no warning.
  - Host access `<all_urls>`: only needed if content-script Metrics are on.
- **Precedent:** ActivityWatch's web watcher uses `tabs` + `alarms` + `<all_urls>` and posts to a localhost HTTP server ([manifest](https://github.com/ActivityWatch/aw-watcher-web/blob/master/src/manifest.json)). Native messaging avoids running an open local port.

## 4. System commands

- **zsh hooks:** `preexec` receives `$1` (what the user typed), `$2` (a single-line, size-limited version with aliases expanded) and `$3` (the full text) ([zsh](https://zsh.sourceforge.io/Doc/Release/Functions.html#Hook-Functions)). `precmd` runs before each prompt; read `$?` first. `EPOCHREALTIME` comes from `zsh/datetime`. `zsocket` opens a Unix-domain connection and returns its fd in `$REPLY` ([zsh modules](https://zsh.sourceforge.io/Doc/Release/Zsh-Modules.html)).
- **How atuin does it:** `preexec` runs `$(atuin history start …)`, a synchronous fork+exec. `precmd` computes a nanosecond duration from `EPOCHREALTIME` and backgrounds `(atuin history end --exit … &)` ([atuin.zsh](https://github.com/atuinsh/atuin/blob/main/crates/atuin/src/shell/atuin.zsh)). That is two processes per command. Atuin then keeps full command lines, guarded by `secrets_filter` (regexes for AWS, GitHub, GitLab, Slack, Stripe, AI-provider keys…), `history_filter` and `cwd_filter` ([config](https://github.com/atuinsh/atuin/blob/main/docs/docs/configuration/config.md)).
- **Atoshi sends far less: no arguments, no cwd, no env.** It skips leading `VAR=value` words, which could carry a secret, and wrapper words like `sudo`. It honours the leading-space opt-out that `HIST_IGNORE_SPACE` uses ([zsh options](https://zsh.sourceforge.io/Doc/Release/Options.html)). It sends `$$` so the core can map the shell → Terminal window through `pbi_ppid`. Sketch, **untested**:

```zsh
zmodload zsh/net/socket zsh/datetime || return
typeset -g _at_fd= _at_t0= _at_prog=
_at_preexec() {
  [[ $1 == ' '* ]] && { _at_prog=; return }            # user opt-out, like HIST_IGNORE_SPACE
  local -a w=(${(z)2})                                 # $2: aliases expanded
  while [[ $w[1] == *=* || $w[1] == (sudo|env|time|nohup|command|builtin|exec|noglob) ]]; do shift w; done
  _at_prog=${w[1]:t} _at_t0=$EPOCHREALTIME
}
_at_precmd() {
  local st=$? ms; [[ -n $_at_prog ]] || return 0
  printf -v ms %.0f $(( (EPOCHREALTIME - _at_t0) * 1000 ))
  [[ -z $_at_fd ]] && zsocket ${ATOSHI_CMD_SOCK:-$HOME/.atoshi/cmd.sock} 2>/dev/null && _at_fd=$REPLY
  [[ -n $_at_fd ]] && { print -u $_at_fd -r -- "$_at_prog $st $ms $$" 2>/dev/null || _at_fd= }
  _at_prog=
}
autoload -Uz add-zsh-hook; add-zsh-hook preexec _at_preexec; add-zsh-hook precmd _at_precmd
```

- **Terminal.app** (demo Mac): `/etc/zshrc` sources `/etc/zshrc_$TERM_PROGRAM`. `/etc/zshrc_Apple_Terminal` adds its own `precmd` hook (`update_terminal_cwd`) through `add-zsh-hook`, so our hook can sit beside it. It also keys per-window session restore on `TERM_SESSION_ID`, which can link a command to its Terminal window and therefore its Episode.
- **Claude Code:** the hook should see only `claude` as one long command. Claude's own commands run through its Bash tool, not the interactive prompt (our inference; verify on the demo). To capture them, use a Claude Code `PreToolUse`/`PostToolUse` hook on `Bash`, which gets `tool_input.command` as JSON on stdin ([hooks](https://code.claude.com/docs/en/hooks)). Apply the same rules: program name only.
- **Alternatives:**
  - **libproc polling:** misses short-lived processes and costs wakeups (inference).
  - **Linux Aya / cn_proc (§2):** catches every exec, including agent and build children. That is more complete but noisy, and cn_proc gives only a pid, so reading `/proc/<pid>/comm` races with process exit. Use it as an opt-in later; the hook comes first.

## 5. Permissions checklist (demo Mac)

- [ ] Run Atoshi from a stable, signed `.app` path. TCC grants follow the code identity, so rebuilds may lose them (**not verified**).
- [ ] **Accessibility** → Atoshi, for window titles (Privacy & Security › Accessibility). Call `AXIsProcessTrustedWithOptions` with the prompt option once.
- [ ] **Input Monitoring** → Atoshi, only if the counters return zeros without it, or if the tap fallback is used ([Apple](https://support.apple.com/guide/mac-help/control-access-to-input-monitoring-on-mac-mchl4cedafb6/mac)).
- [ ] **No** Screen Recording: we use AX for titles, not window-list names or screenshots.
- [ ] **Paste from Other Apps:** only if an alert appears, set Atoshi to *Always Allow*. The setting name comes from an [Apple forum thread](https://developer.apple.com/forums/thread/794560), not from Apple docs.
- [ ] **Brave:** load the extension unpacked; put the host manifest in the Brave (and Chrome) `NativeMessagingHosts/` directories; grant optional `history` for Backfill. **Firefox:** temporary add-on.
- [ ] `~/.zshrc`: source `atoshi.zsh`; open a new Terminal tab. Optional: add the Claude Code `Bash` hook.
- [ ] Pause test: the menu-bar Pause makes the core drop Signals and tells the extension, over the port, to stop sending.

## 6. Resource budget and design rules

**Reference points**
- **ActivityWatch polls.** Its window watcher polls every 1 s; its AFK watcher polls every 5 s with a 180 s timeout ([window](https://github.com/ActivityWatch/aw-watcher-window/blob/master/aw_watcher_window/config.py), [afk](https://github.com/ActivityWatch/aw-watcher-afk/blob/master/aw_watcher_afk/config.py)).
- **Its old macOS AppleScript strategy was costly.** It drove ~60 % CPU in trustd, syspolicyd and a virus scanner ([#45](https://github.com/ActivityWatch/aw-watcher-window/issues/45)) and ~15 % in System Events ([#472](https://github.com/ActivityWatch/activitywatch/issues/472)); a Swift strategy replaced it. Lesson: never spawn a process or script per poll.
- **Apple on timers:** they "prevent the CPU from going to or staying in the idle state". Respond to events instead of polling, and set timer tolerance to "at least 10 percent of the interval" ([Energy guide](https://developer.apple.com/library/archive/documentation/Performance/Conceptual/power_efficiency_guidelines_osx/Timers.html)).
- **Measurement tools:** Activity Monitor › Energy (Energy Impact, Preventing Sleep), `powermetrics` and Instruments ([guide](https://developer.apple.com/library/archive/documentation/Performance/Conceptual/power_efficiency_guidelines_osx/MonitoringEnergyUsage.html)). On Linux: VmRSS in `/proc/<pid>/status` and powertop.

**Targets (our proposal; measure on day 1)**

| What | Target |
|---|---|
| Core capture RSS, excluding the Decision Model | ≤ 15 MB |
| `atoshi native-host` relay RSS | ≤ 3 MB |
| Average CPU, user active | ≤ 0.2 % |
| Wakeups/s, user idle | ≤ 0.2 |
| Process spawns per Signal | 0 |
| Content script per page | 0 timers, 1 summary message |

**Rules**
1. **Push first.** Where a read is unavoidable (idle, Clip, assertions), do it on a push (focus change, Episode close) or on one shared coalesced tick.
2. **One thread per event source family.** macOS: one CFRunLoop thread for NSWorkspace, AX and the optional tap. Linux: one `poll` loop over the socket2, Wayland and command-socket fds. No async runtime is needed for capture (our proposal).
3. **Coalesce every timer.** Dispatch leeway ≥ 10 %; on Linux, `PR_SET_TIMERSLACK` ([man](https://man7.org/linux/man-pages/man2/PR_SET_TIMERSLACK.2const.html)). Stop the tick while the user is idle or Paused.
4. **Counters, not streams:** no mouseMoved tap, and debounce title Signals (~500 ms) so typing in a titled editor does not flood the core.
5. **Signals stay in memory.** Write once per Episode close, in batches.

## 7. Risks and unknowns

- **Pasteboard alerts on 26.6.1 are not verified.**
  - Apple, April 2025: an "upcoming feature" will alert when an app "programmatically reads the general pasteboard". The `detect` methods examine kinds of data "without actually reading them" ([AppKit updates](https://developer.apple.com/documentation/updates/appkit#macOS-pasteboard-privacy), [detectedPatterns](https://developer.apple.com/documentation/appkit/nspasteboard/detectedpatterns(for:))).
  - `accessBehavior` (`default`, `ask`, `alwaysAllow`, `alwaysDeny`) exists since macOS 15.4. `default` means "ask upon programmatic access" ([Apple](https://developer.apple.com/documentation/appkit/nspasteboard/accessbehavior-swift.enum/default)).
  - The macOS 26 release notes say nothing about it. macOS 27.2 "removed" the `EnablePasteboardPrivacyDeveloperPreview` default ([27.2 notes](https://developer.apple.com/documentation/macos-release-notes/macos-27_2-release-notes)).
  - Whether reading `types` triggers the alert is undocumented. Test on the demo with `defaults write <bundle-id> EnablePasteboardPrivacyDeveloperPreview -bool yes`. If `types` triggers it, use `changeCount` alone.
- **macOS 27.3 beta 2 changes Accessibility.** It splits "Device Control and Data Access" into "System & App Protection Override" and "Accessibility", with entitlements for new installs ([27.3 notes](https://developer.apple.com/documentation/macos-release-notes/macos-27_3-release-notes)). The AX title Sensor may need an entitlement later; the 26.6.1 demo is unaffected.
- **Permissions for `CGEventSourceCounterForEventType` / `SecondsSinceLastEventType` on 26.x are not verified.** Test both with no grants first.
- **A dead socket in the zsh hook:** what a write does to an interactive shell when the core is gone (SIGPIPE) is **not verified**. Fallback: append to a spool file under `$TMPDIR` that the core drains.
- **Brave native-messaging directory** on macOS (§3), and the MV3 keep-alive if the host crashes: the worker dies after 30 s and must reconnect on the next event.
- **Linux open points:**
  - ext-data-control is for "privileged" clients, so a compositor may restrict it.
  - The inhibitor inference (v1 vs v2) is untested.
  - Whether Brave on Wayland uses idle-inhibit or the D-Bus ScreenSaver API for video is **not verified**.
  - cn_proc needs `CONFIG_PROC_EVENTS`; the non-root rule is on current mainline, and I did not verify which kernel version added it.

## 8. Sources

All claims are linked inline. Main primary sources: Chrome extension docs (native messaging, service-worker lifecycle, tabs, windows, webNavigation, history, idle, permissions, content scripts, key); Chromium source (`chrome_paths*.cc`, `visit_database.cc`, `history_types.h`, `sql/database.h`, `idle_mac.mm`, `video_wake_lock.cc`, `power_save_blocker_mac.cc`); brave-core and brave-browser#5074; MDN and Extension Workshop; Apple docs (AppKit, ApplicationServices, CoreGraphics, Safari web extensions, macOS 26/27 release notes, Energy Efficiency Guide, Mac User Guide) plus apple-oss-distributions xnu and IOKitUser headers; zsh manual; atuin source and docs; Claude Code hooks docs; Hyprland wiki; wayland.app; the Linux kernel source; man7; systemd udev rules; ActivityWatch source and issues; nspasteboard.org; crates.io and docs.rs. Demo-Mac reads: Brave `Info.plist`, `/etc/zshrc`, `/etc/zshrc_Apple_Terminal`.
