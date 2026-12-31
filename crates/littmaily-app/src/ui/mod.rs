//! Sacred email UX. Dense, virtualized, keyboard-first. Both power modes run
//! IDENTICAL layouts/shortcuts/features — only motion differs (locked).
pub mod compose;
pub mod dav;
pub mod inbox;
pub mod overlays;
pub mod reader;
pub mod settings;
pub mod setup;
pub mod sidebar;
pub mod status_bar;
pub mod toasts;

#[derive(Default)]
pub struct UiState {
    // selection, panels, focus — populated when views land.
}
