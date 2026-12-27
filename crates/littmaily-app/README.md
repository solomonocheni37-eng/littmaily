# Littmaily — cozy post-office email

North star: **juice the workflow, don't replace it.** Paper, stamps, desk lamps.
Every effect must (a) make an action satisfying, (b) give ambient pleasure while
idle, or (c) celebrate a real accomplishment. Never make the user move a camera
to read mail.

## Sacred email invariants (never regress)
1. Skim speed: dense virtualized list (`ScrollArea::show_rows`), keyboard-nav. No 3D between you and the list.
2. Never block input: effects are fire-and-forget ≤300ms; the action completes instantly underneath.
3. Instant undo: destructive juice gets a ~5s Undo toast.
4. One-glance status: unread, sync state, search always visible. No "entering a world".
5. Reduced-motion setting from day one (separate from power mode). Ambient throttles on battery.

## Power model (locked)
- `PowerPlan { Calm, Lively, Auto }` = user preference; **default Auto**.
- Auto: OnAC/NoBattery → Lively; OnBattery → Calm. (Below-20%-force-calm: later.)
- Battery polled off-thread every 30s (starship-battery). Auto-switches defer
  until ~1s of input idle — never fight the user mid-drag/typing.
- **Calm = zero frames while idle.** No ambient loop. Event-triggered 120ms
  fades only. The 3D scene shows its *last rendered frame* (frozen offscreen
  texture); re-render once per ~10min bucket, on resize/DPI change, on hero state.
- **Lively is polite:** ambient 30fps (33ms), 16ms only while interacting;
  pause to frozen-frame on focus loss.
- Mode switches are theater: →Calm settles ~200ms then freezes ("nap");
  →Lively crossfades ~300ms ("stretch awake"). Springs resume, never snap.
- First run: ~2s flourish once ever (skipped under reduced motion). If first
  launch resolves Calm, one nudge toast once: "There's a livelier side — Ctrl+J."
- Indicator: 🍃 calm / ✨ lively chip in the status bar. Toggle: Ctrl+J, persisted.
- Both modes: identical features, shortcuts, layout, colors. Only motion differs.

## Locked timings
| Moment                  | Calm            | Lively                  |
|-------------------------|-----------------|-------------------------|
| State change            | 120ms fade      | 250ms spring (overshoot)|
| Switch → Calm           | settle 200ms → freeze | —                 |
| Switch → Lively         | crossfade 300ms | —                       |
| First-run flourish      | skipped         | ~2s, once ever          |
| Ambient scene           | frozen, ~10min refresh | 30fps / 16ms interacting |
| Undo window             | 5s              | 5s                      |

## Palette (locked)
night `#1A1B2E` · panel `#232442` · coral `#FF6B6B` · mint `#4ECDC4` · gold `#FFD166` (XP)
Fonts: Fredoka (display/ranks) + Inter (body) — see assets/fonts/README.md.

## Architecture line → App { core: MailCore, ui: UiState, scene: SceneState, fx: Vec<Effect> } — subscribers are the scene and 2D fx only.
Delete the XP/rank/quest references (game tier, game/ folder, RankUp).
Build order becomes: 1 motion (governor, springs/fades, freeze pipeline, power poller, toasts) → 2 MailCore port + sacred email UX (virtualized inbox, reader, compose, status bar) → 3 ambient wgpu desk → 4 hero moments → 5 Hub behind a toggle.
Everything else (timings table, Auto plan, calm = zero idle frames, palette, 5s undo) is unchanged. Inbox-zero keeps its golden-hour celebration — pure aesthetics, zero guilt mechanics, which the cozy brief wanted anyway.

**Battery acceptance test:** open app, touch nothing → repaints/min log = 0.

## Build order (do not skip ahead)
1. motion/: RepaintGovernor + springs + fades + freeze pipeline + power poller + toasts
2. game/: XP/ranks/quests/streaks fed by real Juice events
3. scene/: wgpu callback infra, ambient desk, transparent panels, day/night
4. heroes: arrival plane, send-off, inbox-zero golden hour
5. hub/: Tier 3 spatial desk + triage battle mode, behind a toggle

## wgpu notes (Tier 3 prep)
- Pin PowerPreference::LowPower at device creation (can't hot-swap adapters).
- Own depth texture sized to callback rect; egui has no depth.
- Ambient callback on background layer; panels use semi-transparent fills.
- Procedural geometry first (glam); ≤~100k tris, one pass; no glTF until needed.
- Match egui 0.31's CallbackTrait signature exactly before diverging.
