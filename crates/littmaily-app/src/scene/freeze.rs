//! STEP 1/3: the frozen-frame pipeline ("a still from the same film").
//! - Persist the offscreen texture across frames; calm composites it as one
//!   fullscreen quad — zero scene passes.
//! - First calm launch: render exactly ONE frame at startup, then freeze.
//! - Staleness: re-render on timing::FROZEN_REFRESH bucket (~10min day/night
//!   drift), on resize/DPI change, on major state shifts (inbox-zero golden hour).
//! - Settle: on →Calm, fast-forward effects via kill_at (~200ms), render final
//!   frame, freeze. On →Lively, crossfade frozen→live over 300ms.
