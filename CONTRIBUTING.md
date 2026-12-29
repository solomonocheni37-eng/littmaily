# Contributing to Littmaily

Thanks for your interest. Bug fixes in the MIME parser, support for a quirky
CalDAV/CardDAV server, and mail UI polish are all welcome.

## License by directory (read first)

Littmaily is dual-licensed. By submitting a pull request, you agree to
license your contribution under the license applicable to the directory
you modified.

MIT (protocol engines, each with its own `LICENSE-MIT`):

- `crates/email-core/` — IMAP, SMTP, OAuth2, MIME, threading
- `crates/caldav/` — CalDAV sync, iCalendar parsing
- `crates/carddav/` — CardDAV sync, vCard parsing

Business Source License 1.1 (the product, see root `LICENSE`):

- `crates/littmaily-app/` — desktop app, egui/wgpu postal UI
- `crates/storage/` — local storage layer
- `crates/crypto/` — cryptography and key handling

The BSL code converts to Apache License 2.0 on the Change Date,
2030-07-09. If you are unsure which license covers your change, ask in
an issue before writing a large pull request.

## Development setup

Prerequisites: Git and a current stable Rust toolchain (edition 2024).
No Node.js or Tauri tooling is needed; the app is native Rust.

    git clone https://github.com/solomonocheni37-eng/littmaily.git
    cd littmaily
    cargo run -p littmaily-app

Before opening a pull request:

    cargo check --workspace
    cargo test --workspace

CI runs the same two commands on every push and pull request.

## How changes are made

- Small slices, one surface at a time. The app UI lives in
  `crates/littmaily-app/src/ui/` split by surface (inbox, reader,
  compose, sidebar, overlays, status bar, toasts); keep changes inside
  the surface they belong to.
- Open an issue before large UI or architecture changes so the design
  can be reasoned through before code.
- Match the surrounding style. No unrelated reformatting in the same
  pull request.

## Mail UI invariants (never regress)

- Skim speed: dense virtualized list, keyboard navigation. No 3D or
  animation between the user and the list.
- Never block input: effects are fire-and-forget; the action completes
  instantly underneath.
- Instant undo: destructive actions get an undo toast.
- One-glance status: unread, sync state, and filter always visible.
- Calm idles at zero frames. Acceptance test: open the app, touch
  nothing, repaints per minute must be 0 in Calm.
- Calm and Lively have identical features, shortcuts, layout, and
  colors. Only motion differs.
- Remote images stay blocked until the user opts in. External links
  require confirmation with the domain shown first.

Design details and the locked power model live in
`crates/littmaily-app/README.md`.

## Pull requests

- One concern per pull request; say what changed and why.
- UI changes include before/after screenshots.
- State which license directory the change touches.
- List the checks you ran (`cargo check` / `cargo test`).
- Protocol engine changes include a test where practical.
- Never commit credentials, tokens, local databases, or planning files.
