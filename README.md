# Littmaily 📬

[![CI](https://github.com/solomonocheni37-eng/littmaily/actions/workflows/ci.yml/badge.svg)](https://github.com/solomonocheni37-eng/littmaily/actions/workflows/ci.yml)

**Littmaily** is a cozy post-office email client for the desktop, written in
**Rust** with **egui/wgpu**. Paper, stamps, desk lamps: a novel postal look
over a fast, keyboard-first mail workflow.

North star: **juice the workflow, don't replace it.** Every effect must make
an action satisfying, give ambient pleasure while idle, or celebrate a real
accomplishment. Never make the user move a camera to read mail.

> Status: active development. The mail UI is being built in slices; expect
> rough edges and missing pieces (see Roadmap).

## Features

### Mail list
- Postal inbox: stamp/airmail rows, pigeonhole mailbox sidebar, one-glance
  unread and sync state in the status bar.
- Dense virtualized list with keyboard navigation; unread-only toggle and
  newest/oldest sort.
- Instant local filter (Ctrl+K) over loaded mail, with match count and
  clear. Server-side search is on the roadmap.
- Select-visible plus bulk Archive / Delete / Mark unread, with undo toasts.
- Fetch-older paging from the server; drafts mailbox.

### Reader
- Letter-on-desk reading pane with focus mode, action bar, and More menu.
- Attachment parcel strip; remote images stay blocked behind an opt-in
  banner until you ask for them.
- External links require confirmation, domain shown first.

### Compose
- Postcard compose window; reply and forward are visually distinct.
- Validation, discard confirmation, autofocus, Ctrl+Enter to send.

### Power model
- `PowerPlan { Calm, Lively, Auto }`, default Auto: AC power is Lively,
  battery is Calm. Toggle with Ctrl+J.
- **Calm idles at zero frames.** No ambient loop; event-triggered fades only.
- Lively is polite: ambient motion pauses on focus loss and never fights
  typing or dragging.
- Both modes: identical features, shortcuts, layout, and colors. Only
  motion differs.

## Architecture

Cargo workspace, Rust edition 2024:

| Crate | What it is | License |
|---|---|---|
| `crates/littmaily-app` | Desktop app: egui/wgpu postal UI, binary `littmaily` | BSL 1.1 |
| `crates/email-core` | IMAP, SMTP, OAuth2, MIME parsing, auto-discovery, threading | MIT |
| `crates/caldav` | CalDAV client, RFC 6578 sync-collection, RFC 6764 discovery, iCalendar parsing | MIT |
| `crates/carddav` | CardDAV client, RFC 6578 sync-collection, RFC 6764 discovery, vCard parsing | MIT |
| `crates/storage` | Local storage layer | BSL 1.1 |
| `crates/crypto` | Cryptography and key handling | BSL 1.1 |

The app UI is split by surface under `crates/littmaily-app/src/ui/`
(inbox, reader, compose, sidebar, overlays, status bar, toasts), with the
postal theme in `theme.rs`. Design invariants and the locked power model
live in [`crates/littmaily-app/README.md`](crates/littmaily-app/README.md).

Calendar and contacts engines (`caldav`, `carddav`) are in the workspace;
their UI is not wired into the app yet.

## Build and run

Prerequisite: a current stable [Rust](https://www.rust-lang.org/tools/install)
toolchain (edition 2024).

```bash
git clone https://github.com/solomonocheni37-eng/littmaily.git
cd littmaily
cargo run -p littmaily-app



```

Checks:

```bash
cargo check --workspace
cargo test --workspace
cargo test -p littmaily-app
```

Account setup and settings UI are still being completed; see Roadmap.

## Shortcuts

| Key | Action |
|---|---|
| Ctrl+K | Focus mail filter |
| Esc | Clear filter, then unfocus |
| c | Compose |
| Ctrl+Enter | Send (in compose) |
| F | Reader focus mode |
| Shift+F | Forward |
| E | Archive |
| X | Delete |
| U | Mark unread |
| Ctrl+J | Toggle Calm / Lively |

## Roadmap

- Server-side search (current filter is local, over loaded mail)
- Settings, account setup, and account management UI
- Outbox and action completion hardening
- Draft Cc/Bcc and attachment persistence
- Recipient autocomplete
- Calendar and contacts UI on the `caldav` / `carddav` engines
- Native release workflow and packaging
- Final acceptance pass over the full mail UI

## Licensing

Littmaily uses a dual-licensing model:

- **MIT**: the protocol engines, `crates/email-core`, `crates/caldav`, and
  `crates/carddav`. Each carries its own `LICENSE-MIT`.
- **Business Source License 1.1**: the product, `crates/littmaily-app`,
  `crates/storage`, and `crates/crypto`. See [`LICENSE`](LICENSE) for the
  Additional Use Grant and alternative commercial licensing contact.
  Change Date is **2030-07-09**, after which the BSL code converts to
  Apache License 2.0.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md). Note the license-by-directory
rule before opening a pull request.
