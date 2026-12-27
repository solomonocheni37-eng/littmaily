//! Sacred email UX. Dense, virtualized, keyboard-first. Both power modes run
//! IDENTICAL layouts/shortcuts/features — only motion differs (locked).
pub mod compose;
pub mod inbox;
pub mod reader;
pub mod status_bar;
pub mod toasts;

#[derive(Default)]
pub struct UiState {
    // selection, panels, focus — populated when views land.
}
