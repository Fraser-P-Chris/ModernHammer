//! What each key of a mission record holds, so the record form (B6) can
//! show the right box and refuse values the game could not store.
//!
//! Sizes and word lists follow the converter's field tables
//! (`tools/rs/h95_formats/src/records.rs`, from DESIGN §4.2–4.4). Keys not
//! described here are shown read-only and saved unchanged.

/// How a key is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Shown, not edited (`raw_…`, hex, square lists, unknown keys).
    ReadOnly,
    /// A whole number in this range.
    Int { min: i64, max: i64 },
    /// One of these words.
    Words(&'static [&'static str]),
    /// Text of at most `max` bytes (Latin-1); empty is written `(empty)`.
    Text { max: usize },
    /// `x y level`, on the map.
    Pos,
    /// The id of a record in `file`, or `none` if `none` is true.
    Link { file: &'static str, none: bool },
    /// Up to `max` ids of records in `file`, or `none`.
    LinkList { file: &'static str, max: usize },
    /// Exactly `slots` places, each an id in `file` or `empty`.
    LinkSlots { file: &'static str, slots: usize, empty: &'static str },
    /// Exactly `slots` places, each a number 0–`max` or `-`.
    NumberSlots { slots: usize, max: i64 },
    /// One square `x,y,level` on the map, or `-`.
    Square,
}

/// Keys the form shows read-only because another tool keeps them right:
/// squad membership is managed in Units mode (B11), both ways.
pub fn managed(kind: &str, key: &str) -> bool {
    matches!(
        (kind, key),
        ("unit", "squad") | ("squad", "units" | "reactor") | ("reactor", "premade_squad" | "premade_vehicle")
            | ("objective", "kind" | "which")
            | ("vehicle", "direction")
    )
}

/// The record files the form edits: file name, block kind, shown name.
pub const RECORD_FILES: [(&str, &str, &str); 13] = [
    ("units.txt", "unit", "units"),
    ("vehicles.txt", "vehicle", "vehicles"),
    ("canisters.txt", "canister", "canisters"),
    ("triggers.txt", "trigger", "triggers"),
    ("reactors.txt", "reactor", "reactors"),
    ("objectives.txt", "objective", "objectives"),
    ("items.txt", "item", "items"),
    ("squads.txt", "squad", "squads"),
    ("animations.txt", "animation", "animations"),
    ("sounds.txt", "sound", "sounds"),
    ("starts.txt", "start", "starts"),
    ("spells.txt", "spell", "spells"),
    ("effects.txt", "effect", "effects"),
];

const U8: Field = Field::Int { min: 0, max: 255 };
const U16: Field = Field::Int { min: 0, max: 65535 };
const I16: Field = Field::Int { min: -32768, max: 32767 };
const U32: Field = Field::Int { min: 0, max: 4_294_967_295 };
const I32: Field = Field::Int { min: -2_147_483_648, max: 2_147_483_647 };
const ITEM: Field = Field::Link { file: "items.txt", none: true };

pub const DIRECTIONS: &[&str] = &["n", "ne", "e", "se", "s", "sw", "w", "nw"];

pub const CHAR_TYPES: &[&str] = &[
    "deleted",
    "tactical_marine",
    "assault_marine",
    "devastator_marine",
    "terminator",
    "apothecary",
    "techmarine",
    "chaplain",
    "librarian",
    "captain",
    "chaos_space_marine",
    "chaos_lord",
    "chaos_chaplain",
    "chaos_sorcerer",
    "chaos_terminator",
    "khorne_berzerker",
    "bloodthirster",
    "bloodletter",
    "flesh_hound",
    "lord_of_change",
    "flamer_of_tzeentch",
    "pink_horror",
    "blue_horror",
    "chaos_cultist",
    "not_initialised",
];

pub const ARMOUR_TYPES: &[&str] = &["power", "terminator", "bloodthirster", "daemonic_aura", "primitive", "horror"];

pub const VEHICLE_TYPES: &[&str] = &[
    "deleted",
    "ultramarine_rhino",
    "ultramarine_predator",
    "ultramarine_land_speeder",
    "ultramarine_dreadnought",
    "chaos_rhino",
    "chaos_predator",
    "chaos_dreadnought",
];

pub const CANISTER_TYPES: &[&str] = &["deleted", "single_item", "dead_body", "box", "pile"];

pub const TRIGGER_TYPES: &[&str] = &[
    "deleted",
    "proximity",
    "turn",
    "character",
    "minimum_enemies",
    "key",
    "button",
    "destroy_object",
];

pub const REACTOR_TYPES: &[&str] =
    &["deleted", "door_lock", "trap", "message", "premade_reinforcement", "generic_reinforcement"];

pub const ITEM_TYPES: &[&str] = &[
    "deleted",
    "weapon",
    "grenade",
    "medipack",
    "scanner",
    "geneseed",
    "clip",
    "door_key_7",
    "door_key_8",
    "door_key_9",
    "door_key_10",
];

/// The 64-byte header every map-object record starts with.
fn header(key: &str) -> Option<Field> {
    Some(match key {
        "pos" => Field::Pos,
        "direction" => Field::Words(DIRECTIONS),
        "animation_id" => U32,
        "animation_group" => I16,
        _ => return None,
    })
}

/// How key `key` of a block of kind `kind` (`unit`, `trigger` …) is edited.
pub fn field(kind: &str, key: &str) -> Field {
    use Field::*;
    if key.starts_with("raw_") || key.ends_with("_hex") || key.ends_with("_leftover") {
        return ReadOnly;
    }
    let on_map = !matches!(kind, "item" | "squad" | "spell" | "effect");
    if on_map && kind != "unit" && let Some(f) = header(key) {
        return f;
    }
    match (kind, key) {
        ("unit", "pos") => Pos,
        ("unit", "facing" | "squad" | "colour_translation" | "squad_place" | "initiative" | "attacks") => U8,
        ("unit", "animation_id") => U32,
        ("unit", "animation_group") => I16,
        ("unit", "armour_type") => Words(ARMOUR_TYPES),
        ("unit", "armour_rating") => I16,
        ("unit", k) if k.starts_with("reinforce_") => U8,
        ("unit", "extra_animation_id") => I32,
        ("unit", "selected_weapon" | "health" | "action_points" | "kill_experience") => U16,
        ("unit", "character_trigger" | "jump_fuel" | "fear_radius" | "terror_radius") => U16,
        ("unit", "type") => Words(CHAR_TYPES),
        ("unit", "name") => Text { max: 79 },
        (
            "unit",
            "weapon_skill" | "ballistic_skill" | "max_health" | "leadership" | "toughness" | "strength"
            | "max_action_points" | "rank",
        ) => U8,
        ("unit", "terminator_honours" | "experience") => U32,
        ("unit", "ranged_weapon" | "clip" | "melee_weapon") => ITEM,
        ("unit", "equipment") => LinkSlots { file: "items.txt", slots: 12, empty: "none" },
        ("unit", "known_spells") => NumberSlots { slots: 4, max: 255 },
        ("unit", "alt_start") => Square,

        ("vehicle", "type") => Words(VEHICLE_TYPES),
        (
            "vehicle",
            "ballistic_skill" | "weapon_skill" | "strength" | "toughness" | "leadership" | "max_action_points",
        ) => U8,
        ("vehicle", "action_points" | "kill_experience") => U16,

        ("canister", "type") => Words(CANISTER_TYPES),
        ("canister", "body_type") => U8,

        ("trigger", "type") => Words(TRIGGER_TYPES),
        ("trigger", "enables" | "activates") => LinkList { file: "reactors.txt", max: 50 },
        ("trigger", "single_use" | "needs_line_of_sight") => U32,
        (
            "trigger",
            "radius" | "max_count" | "count" | "character_kind" | "min_enemies" | "max_enemies" | "key_colour",
        ) => U8,

        ("reactor", "enabled") => U8,
        ("reactor", "type") => Words(REACTOR_TYPES),
        ("reactor", "trap_weapon") => ITEM,
        ("reactor", "auto_target" | "one_shot_per_turn" | "has_shot") => U32,
        // `message` lines (the in-game text) are edited in the B14 panel,
        // where a line may be empty.
        ("reactor", "record_message") => Text { max: 255 },
        ("reactor", "sound") => Text { max: 7 },
        ("reactor", "premade_squad" | "premade_vehicle" | "squad_type" | "squad_level" | "ai_type") => U8,

        ("objective", "importance") => Words(&["deleted", "primary", "secondary"]),
        ("objective", "kind") => Words(&["square", "unit", "map_object", "item"]),
        ("objective", "goal") => Words(&["get_to", "kill", "manipulate", "pick_up"]),
        ("objective", "result") => Words(&["victory", "defeat", "one_goal"]),
        ("objective", "who") => Words(&["anyone", "techmarine", "apothecary", "chaplain"]),
        ("objective", "which" | "radius") => U8,
        ("objective", "action_points" | "experience" | "alt_experience") => U16,
        ("objective", "alt_destroy") => U32,

        ("item", "type") => Words(ITEM_TYPES),
        ("item", "holder_index" | "shots_left") => U16,
        ("item", "holder_kind") => Words(&["unit", "vehicle", "canister"]),
        (
            "item",
            "item_trigger" | "delay" | "from_unit" | "key_trigger" | "status" | "weapon_def" | "second_status",
        ) => U8,
        ("item", "ultra_equipment" | "combi_weapon") => U32,
        ("item", "in_weapon" | "clip" | "second_clip") => ITEM,

        ("squad", "type" | "reactor") => U8,
        ("squad", "units") => LinkSlots { file: "units.txt", slots: 5, empty: "-" },

        ("animation", "animated_type" | "visibility" | "protection") => U8,
        ("animation", "min_delay_ms" | "delay_range_ms") => U32,

        ("sound", "trigger_type" | "radius") => U8,
        ("sound", "needs_line_of_sight" | "volume" | "audio_type") => U32,
        ("sound", "wave_file") => Text { max: 259 },
        ("sound", "min_interval" | "max_interval" | "constant_volume") => I16,

        ("start", "pos") => Pos,
        _ => ReadOnly,
    }
}

/// The block kind of a record file (`units.txt` -> `unit`).
pub fn block_kind(file: &str) -> Option<&'static str> {
    RECORD_FILES.iter().find(|(f, _, _)| *f == file).map(|(_, k, _)| *k)
}
