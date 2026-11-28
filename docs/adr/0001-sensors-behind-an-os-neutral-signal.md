# Sensors behind an OS-neutral Signal; Linux is production, macOS is the demo

Atoshi captures behaviour through small Sensors (per-OS ones for focus, input, idle, clipboard and process, plus a browser extension) that all emit Signals in one OS-neutral format. Everything downstream (Episodes, rules, Decision Model, Lenses, Twin, Agent bridge) is shared code. Linux is the production target and macOS is where the first demo is built, so porting means writing Sensors and never touching the core. We capture at the app level (accessibility, compositor IPC, browser extension), not at the kernel or network level.

## Considered Options

- **macOS Endpoint Security and Network Extension (TLS SNI):** both need Apple-granted entitlements and system extensions, so nobody building from source could run them. `libproc` gives process parent/child without them.
- **Network-level domain capture (SNI, DNS) on any OS:** Encrypted Client Hello and DNS-over-HTTPS increasingly hide it, while the browser always knows the exact URL.
- **"Silent" permissions via signed TCC entitlements:** not possible outside MDM-managed Macs, and against Atoshi's transparency promise. Atoshi asks once, plainly.

## Consequences

- On Linux, eBPF (via Aya) is used only where it is strongest: process lineage.
- On Wayland there is no universal focus API; focus comes from compositor IPC, Hyprland first.
