//! Fixes for the original game's own bugs, each off by default so the
//! port plays and looks like Rev 0 (the reference the Dolphin checks use).
//! `GDL_FIXES=lighting,...` turns them on; `GDL_FIXES=all` turns on every
//! one. Each is listed in `docs/fixes.md` with what the game does and what
//! the fix changes. A fix never touches the game's state, only how it's
//! drawn or heard, so players with different fixes stay in step online.

use std::sync::OnceLock;

/// Software lighting with the light's real direction: the game uses its
/// light matrix transposed, so only the light's X reaches the normals
/// (`docs/rendering.md`, "Lighting").
pub const LIGHTING: &str = "lighting";

/// Every fix, for `GDL_FIXES=all` and the docs.
pub const ALL: [&str; 1] = [LIGHTING];

fn chosen() -> &'static [String] {
    static FIXES: OnceLock<Vec<String>> = OnceLock::new();
    FIXES.get_or_init(|| {
        let list = std::env::var("GDL_FIXES").unwrap_or_default();
        let names: Vec<String> = list.split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
        if names.iter().any(|n| n == "all") { ALL.iter().map(|s| s.to_string()).collect() } else { names }
    })
}

/// Whether fix `name` is on.
pub fn on(name: &str) -> bool {
    chosen().iter().any(|n| n == name)
}
