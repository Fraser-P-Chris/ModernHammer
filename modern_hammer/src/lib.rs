//! ModernHammer: code shared by the Hammer95 map editor and HammerClient.
//!
//! Plain Rust only, no Bevy. Moved here from `hammer95/editor/src`
//! (2026-12-12) without changes: our text format, map state, tilesets,
//! drawing order, animations, units, mission records, line of sight and
//! record fields. The editor's editing code (undo, records forms, map
//! check, rules for new characters) stays in the editor for now.

pub mod anim;
pub mod fields;
pub mod map;
pub mod records;
pub mod text;
pub mod tileset;
pub mod units;
pub mod vehicles;
pub mod objectives;
pub mod canisters;
pub mod edit;
pub mod links;
pub mod mission;
pub mod roster;
/// Version of this core, so children can check which one they built with.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
