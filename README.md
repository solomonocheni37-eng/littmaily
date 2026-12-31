<div align="center">

# Littmaily 📬

### A cozy post-office email client for the desktop

Paper, stamps, pigeonholes, and a desk lamp, over a fast,
keyboard-first mail workflow. Written in **Rust** with **egui/wgpu**.
No webview, no Electron, no Node.

[![CI](https://github.com/solomonocheni37-eng/littmaily/actions/workflows/ci.yml/badge.svg)](https://github.com/solomonocheni37-eng/littmaily/actions/workflows/ci.yml)
![Rust edition 2024](https://img.shields.io/badge/Rust-edition%202024-orange)
![Native egui/wgpu](https://img.shields.io/badge/UI-egui%20%2F%20wgpu-blue)

**Juice the workflow, don't replace it.** Every effect must make an
action satisfying, give ambient pleasure while idle, or celebrate a
real accomplishment. Never make the user move a camera to read mail.

</div>

> **Status:** active development, built in tested slices. The full mail
> loop works end to end: setup, sync, search, read, compose, draft,
> send, archive. Calendar and contacts sit in the sidebar on CalDAV/CardDAV.

## Highlights

|  |  |
|---|---|
| 📥 **Postal inbox** | Stamp-and-airmail rows, pigeonhole sidebar, dense virtualized list, keyboard navigation, unread-only toggle, newest/oldest sort |
| 🔎 **Two-speed search** | Instant local filter with `Ctrl+K`; press `Enter` to search the server in the current mailbox |
| ✉️ **Letter reader** | Letter-on-desk reading pane, focus mode, attachment parcel strip |
| 🛡️ **Private by default** | Remote images blocked behind an opt-in banner; external links confirm with the domain shown first |
| 📝 **Postcard compose** | To/Cc/Bcc, recipient autocomplete from your history and contacts, reply and forward visually distinct |
| 💾 **Drafts that remember** | Cc, Bcc, and attachments persist; reopening a draft restores all three |
| 📮 **A real Outbox** | 10-second undo window, queued/sending/failed states, retry and cancel, backoff, Sent copy filed in the provider's real Sent folder |
| 🌧️ **Offline actions** | Archive, delete, star, and read queue locally, retry with backoff, and archive resolves the provider's real archive folder |
| 🔑 **Proper setup** | Provider discovery, IMAP login test before saving, passwords in the OS keyring |
| ⚙️ **Settings** | Motion plan, reduced motion, perf overlay, sender icons, avatar services, sync window, account removal |
| 🗓 **Calendar & contacts** | Agenda and address book in the sidebar, create/edit/delete over CalDAV/CardDAV; Gmail needs Google OAuth for DAV, not wired yet |
| 📦 **Native releases** | Linux, Windows, and macOS builds on GitHub Releases with SHA-256 checksums; Settings checks for a newer version and opens the right download |

## The power model

| Mode | Behaviour |
|---|---|
| **Calm** | **Idles at zero frames.** No ambient loop; event-triggered fades only |
| **Lively** | Ambient motion that pauses on focus loss and never fights typing or dragging |
| **Auto** | AC power is Lively, battery is Calm (default) |

Cycle with `Ctrl+J`. Calm and Lively have **identical features,
shortcuts, layout, and colors**. Only motion differs.

## Architecture

Cargo workspace, Rust edition 2024:

| Crate | What it is | License |
|---|---|---|
| `crates/littmaily-app` | Desktop app: egui/wgpu postal UI, binary `littmaily` | BSL 1.1 |
| `crates/email-core` | IMAP, SMTP, OAuth2, MIME parsing, auto-discovery, threading | MIT |
| `crates/caldav` | CalDAV client, RFC 6578 sync-collection, RFC 6764 discovery, iCalendar parsing | MIT |
| `crates/carddav` | CardDAV client, RFC 6578 sync-collection, RFC 6764 discovery, vCard parsing | MIT |
| `crates/storage` | SQLCipher storage, FTS5 search, outbox, pending actions | BSL 1.1 |
| `crates/crypto` | Cryptography and key handling | BSL 1.1 |

The UI is split by surface under `crates/littmaily-app/src/ui/`
(inbox, reader, compose, sidebar, setup, settings, overlays, status
bar, toasts), with the postal theme in `theme.rs`. The core owns the
tokio runtime and talks to the UI thread over channels only; it never
blocks input. Design invariants and the locked power model live in
[`crates/littmaily-app/README.md`](crates/littmaily-app/README.md).

## Build and run

Prerequisite: a current stable
[Rust](https://www.rust-lang.org/tools/install) toolchain (edition 2024),
plus a Secret Service provider on Linux (gnome-keyring or KeePassXC)
for the OS keyring.

    git clone https://github.com/solomonocheni37-eng/littmaily.git
    cd littmaily
    cargo run -p littmaily-app

On first run, add an account from the sidebar; discovery fills in the
server settings for common providers and the login is tested before
anything is saved.

Checks:

    cargo check --workspace
    cargo test --workspace

## Shortcuts

| Key | Action |
|---|---|
| `Ctrl+K` | Focus mail filter |
| `Enter` in filter | Search server in current mailbox |
| `Esc` | Clear filter, then unfocus |
| `c` | Compose |
| `Ctrl+Enter` | Send (in compose) |
| `F` | Reader focus mode |
| `Shift+F` | Forward |
| `E` | Archive |
| `X` | Delete |
| `U` | Mark unread |
| `Ctrl+J` | Cycle Calm / Lively / Auto |
| `Ctrl+,` | Settings |

## Roadmap

- [x] Calendar and contacts UI on the `caldav` / `carddav` engines
- [x] Native release workflow, packaging, and in-app update
- [ ] Final acceptance pass over the full mail UI

## Licensing

Littmaily uses a dual-licensing model:

- **MIT**: the protocol engines, `crates/email-core`, `crates/caldav`,
  and `crates/carddav`. Each carries its own `LICENSE-MIT`.
- **Business Source License 1.1**: the product, `crates/littmaily-app`,
  `crates/storage`, and `crates/crypto`. See [`LICENSE`](LICENSE) for
  the Additional Use Grant and alternative commercial licensing
  contact. Change Date is **2030-07-09**, after which the BSL code
  converts to Apache License 2.0.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Note the license-by-directory
rule before opening a pull request: small slices, one surface at a
time, and the mail UI invariants there are never to regress.
