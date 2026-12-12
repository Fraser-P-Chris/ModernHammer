//! Triggers and reactors (EDITOR_FEATURES B14): placing them with the
//! usual values of their type, the links between them (a trigger
//! *activates* and *enables* reactors), a character trigger's watched
//! character, a trap's weapon and a message reactor's text.

use crate::canisters::{ItemKind, NewItem, Weapon, new_item};
use crate::edit::{Change, Command, find_record};
use crate::map::MapState;
use crate::roster::next_number;
use crate::text::{Block, Entry};

/// Trigger types that can be placed, as their `type` word.
pub const NEW_TRIGGERS: [&str; 7] = ["proximity", "turn", "character", "minimum_enemies", "key", "button", "destroy_object"];

/// Reactor types that can be placed (premade reinforcements come with
/// squads, B11).
pub const NEW_REACTORS: [&str; 4] = ["door_lock", "trap", "message", "generic_reinforcement"];

/// The two link keys of a trigger.
pub const LINK_KEYS: [&str; 2] = ["activates", "enables"];

/// At most this many reactors in each link list (50 bytes each).
pub const MAX_LINKS: usize = 50;

/// A trap's weapon when placed: Frag Grenade (the usual one, 363 of 414).
pub const DEFAULT_TRAP_WEAPON: u8 = 63;

fn entry(key: &str, value: impl Into<String>) -> Entry {
    Entry { key: key.into(), value: value.into(), line: 0 }
}

/// The 64-byte header keys every map-object record starts with.
fn header(pos: [i32; 3], direction: &str, class: &str) -> Vec<Entry> {
    vec![
        entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
        entry("raw_0003", "00"),
        entry("direction", direction),
        entry("class", class),
        entry("raw_0006", "0000"),
        entry("animation_id", "0"),
        entry("animation_group", "0"),
        entry("raw_000e", "00*38 020000000000000032000000"),
    ]
}

/// A new trigger record of type `kind` (DESIGN §4.4, usual values per
/// type in the maps).
pub fn new_trigger(kind: &str, pos: [i32; 3], id: String) -> Result<Block, String> {
    // single_use, line of sight, radius, raw_00b1, character kind,
    // min / max enemies, raw_00c2.
    let (single, los, radius, b1, ck, min, max, c2) = match kind {
        "proximity" => (1, 1, 3, "0000000100000000000000", 255, 255, 0, "0000"),
        "turn" => (1, 0, 0, "00*11", 255, 255, 0, "0000"),
        "character" => (1, 0, 0, "00*11", 1, 255, 0, "0000"),
        "minimum_enemies" => (0, 0, 0, "00*11", 255, 10, 35, "0000"),
        "key" => (1, 0, 0, "0000000100000000000000", 255, 255, 0, "0000"),
        "button" => (0, 0, 0, "000000ff000000ff000000", 255, 255, 0, "0000"),
        "destroy_object" => (1, 0, 0, "00*11", 255, 255, 0, "0300"),
        _ => return Err(format!("{kind} is not a trigger type that can be placed")),
    };
    let mut e = header(pos, "n", "trigger");
    e.extend([
        entry("type", kind),
        entry("enables", "none"),
        entry("activates", "none"),
        entry("raw_00a5", "000000"),
        entry("single_use", single.to_string()),
        entry("needs_line_of_sight", los.to_string()),
        entry("radius", radius.to_string()),
        entry("raw_00b1", b1),
        entry("max_count", "0"),
        entry("count", "0"),
        entry("character_kind", ck.to_string()),
        entry("min_enemies", min.to_string()),
        entry("max_enemies", max.to_string()),
        entry("key_colour", "0"),
        entry("raw_00c2", c2),
    ]);
    Ok(Block { kind: "trigger".into(), args: vec![id], line: 0, entries: e, rows: Vec::new() })
}

/// A new reactor record of type `kind`; a trap names `trap_weapon`.
pub fn new_reactor(kind: &str, pos: [i32; 3], id: String, trap_weapon: Option<&str>) -> Result<Block, String> {
    let (direction, sound, squad_type, ai, raw15d) = match kind {
        "door_lock" => ("n", "(empty)", 0, 0, "000000"),
        "trap" => ("8", "(empty)", 0, 0, "000000"),
        "message" => ("n", "0", 0, 0, "000000"),
        "generic_reinforcement" => ("n", "(empty)", 22, 5, "010000"),
        _ => return Err(format!("{kind} is not a reactor type that can be placed")),
    };
    let mut e = header(pos, direction, "reactor");
    e.extend([
        entry("enabled", "1"),
        entry("type", kind),
        entry("trap_weapon", trap_weapon.unwrap_or("none")),
        entry("auto_target", "0"),
        entry("one_shot_per_turn", "0"),
        entry("has_shot", "0"),
        entry("record_message", "(empty)"),
        entry("sound", sound),
        entry("premade_squad", "0"),
        entry("premade_vehicle", "255"),
        entry("squad_type", squad_type.to_string()),
        entry("squad_level", "0"),
        entry("ai_type", ai.to_string()),
        entry("raw_015d", raw15d),
    ]);
    if kind == "message" {
        e.push(entry("message", ""));
    }
    Ok(Block { kind: "reactor".into(), args: vec![id], line: 0, entries: e, rows: Vec::new() })
}

/// The records of `file` standing on `square` (block indices), deleted
/// ones left out.
pub fn on_square(map: &MapState, file: &str, square: [i32; 3]) -> Vec<usize> {
    let pos = format!("{} {} {}", square[0], square[1], square[2]);
    map.files.get(file).map_or(Vec::new(), |f| {
        f.blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.get("pos").is_some_and(|e| e.value == pos) && b.get("type").is_none_or(|e| e.value != "deleted"))
            .map(|(i, _)| i)
            .collect()
    })
}

/// What can be placed: a trigger or reactor type word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewRecord {
    Trigger(&'static str),
    Reactor(&'static str),
}

impl Default for NewRecord {
    fn default() -> Self {
        NewRecord::Trigger("proximity")
    }
}

/// Place a new trigger or reactor on `pos` (B14). A trap also gets a
/// weapon item of its own.
pub fn place(map: &MapState, weapons: &[Weapon], what: NewRecord, pos: [i32; 3]) -> Result<Command, String> {
    if map.index(pos[0], pos[1], pos[2]).is_none() {
        return Err(format!("{} {} level {} is off the map", pos[0], pos[1], pos[2]));
    }
    let mut changes = Vec::new();
    let name;
    match what {
        NewRecord::Trigger(kind) => {
            let f = map.files.get("triggers.txt").ok_or("the map has no triggers.txt")?;
            let id = format!("t{}", next_number(map, "triggers.txt", "t"));
            name = format!("Place trigger {id} ({kind})");
            changes.push(Change::AddBlock { file: "triggers.txt".into(), at: f.blocks.len(), block: new_trigger(kind, pos, id)? });
        }
        NewRecord::Reactor(kind) => {
            let f = map.files.get("reactors.txt").ok_or("the map has no reactors.txt")?;
            if let Some(&r) = on_square(map, "reactors.txt", pos).first() {
                return Err(format!("{} is already on this square (one reactor per square)", f.blocks[r].id()));
            }
            let id = format!("r{}", next_number(map, "reactors.txt", "r"));
            let mut weapon = None;
            if kind == "trap" {
                let items = map.files.get("items.txt").ok_or("the map has no items.txt")?;
                let iid = format!("i{}", next_number(map, "items.txt", "i"));
                changes.push(Change::AddBlock { file: "items.txt".into(), at: items.blocks.len(), block: trap_item(weapons, DEFAULT_TRAP_WEAPON, iid.clone()) });
                weapon = Some(iid);
            }
            name = format!("Place reactor {id} ({kind})");
            changes.insert(0, Change::AddBlock { file: "reactors.txt".into(), at: f.blocks.len(), block: new_reactor(kind, pos, id, weapon.as_deref())? });
        }
    }
    Ok(Command { name: format!("{name} at {} {} level {}", pos[0], pos[1], pos[2]), changes })
}

/// A trap's weapon item: a weapon held by nobody, as in the maps.
fn trap_item(weapons: &[Weapon], def: u8, id: String) -> Block {
    let mut b = new_item(weapons, NewItem { kind: ItemKind::Weapon, def }, "65535", id);
    for e in b.entries.iter_mut() {
        match e.key.as_str() {
            "holder_kind" => e.value = "unit".into(),
            "ultra_equipment" => e.value = "0".into(),
            _ => {}
        }
    }
    b
}

/// The reactor ids a trigger's link key holds.
pub fn linked(trigger: &Block, key: &str) -> Vec<String> {
    trigger.get(key).map_or(Vec::new(), |e| e.value.split(' ').filter(|t| !matches!(*t, "none" | "")).map(str::to_string).collect())
}

/// Tick (`on`) or untick reactor `reactor` (an id) in trigger block
/// `at`'s link key `key` (B14).
pub fn set_link(map: &MapState, at: usize, key: &str, reactor: &str, on: bool) -> Result<Option<Command>, String> {
    if !LINK_KEYS.contains(&key) {
        return Err(format!("{key} is not a link key"));
    }
    let t = map.files.get("triggers.txt").and_then(|f| f.blocks.get(at)).ok_or("no such trigger")?;
    if find_record(map, "reactors.txt", reactor).is_none() {
        return Err(format!("there is no reactor {reactor}"));
    }
    let mut ids = linked(t, key);
    let has = ids.iter().any(|i| i == reactor);
    if has == on {
        return Ok(None);
    }
    if on {
        if ids.len() >= MAX_LINKS {
            return Err(format!("{} already {key} {MAX_LINKS} reactors, the most there is room for", t.id()));
        }
        ids.push(reactor.to_string());
    } else {
        ids.retain(|i| i != reactor);
    }
    let mut new = t.entries.clone();
    if let Some(e) = new.iter_mut().rfind(|e| e.key == key) {
        e.value = if ids.is_empty() { "none".into() } else { ids.join(" ") };
    }
    let verb = if on { "now" } else { "no longer" };
    Ok(Some(Command {
        name: format!("{} {verb} {key} {reactor}", t.id()),
        changes: vec![Change::Keys { file: "triggers.txt".into(), block: at, old: t.entries.clone(), new }],
    }))
}

/// Every link: (trigger block, reactor block, key), for the lines.
pub fn all_links(map: &MapState) -> Vec<(usize, usize, &'static str)> {
    let (Some(ts), Some(rs)) = (map.files.get("triggers.txt"), map.files.get("reactors.txt")) else { return Vec::new() };
    let index: std::collections::HashMap<String, usize> = rs.blocks.iter().enumerate().map(|(i, b)| (b.id(), i)).collect();
    let mut out = Vec::new();
    for (i, t) in ts.blocks.iter().enumerate() {
        if t.get("type").is_some_and(|e| e.value == "deleted") {
            continue;
        }
        for key in LINK_KEYS {
            for r in linked(t, key) {
                if let Some(&rb) = index.get(&r) {
                    out.push((i, rb, key));
                }
            }
        }
    }
    out
}

/// The unit a character trigger watches (its `min_enemies`), if any.
pub fn watched(map: &MapState, trigger: &Block) -> Option<usize> {
    let n = trigger.get("min_enemies")?.value.clone();
    find_record(map, "units.txt", &format!("u{n}"))
}

/// Make character trigger block `at` watch unit `unit` (an id, or
/// `None`): sets the trigger's `min_enemies` and the unit's
/// `character_trigger`, and clears the old unit's (B14).
pub fn set_watched(map: &MapState, at: usize, unit: Option<&str>) -> Result<Command, String> {
    let t = map.files.get("triggers.txt").and_then(|f| f.blocks.get(at)).ok_or("no such trigger")?;
    if t.get("type").is_none_or(|e| e.value != "character") {
        return Err(format!("{} is not a character trigger", t.id()));
    }
    let tn = t.id().strip_prefix('t').ok_or("trigger id is not t<number>")?.to_string();
    let units = map.files.get("units.txt").ok_or("the map has no units.txt")?;
    let new_unit = match unit {
        Some(id) => Some(find_record(map, "units.txt", id).ok_or_else(|| format!("there is no unit {id}"))?),
        None => None,
    };
    let un = match unit {
        Some(id) => {
            let n = id.strip_prefix('u').and_then(|v| v.parse::<u32>().ok()).ok_or("unit id is not u<number>")?;
            if n > 254 {
                return Err(format!("{id}: a character trigger can only watch units u0–u254"));
            }
            n.to_string()
        }
        None => "255".into(),
    };
    let mut changes = Vec::new();
    let mut tn_entries = t.entries.clone();
    if let Some(e) = tn_entries.iter_mut().rfind(|e| e.key == "min_enemies") {
        e.value = un;
    }
    if tn_entries != t.entries {
        changes.push(Change::Keys { file: "triggers.txt".into(), block: at, old: t.entries.clone(), new: tn_entries });
    }
    for (i, u) in units.blocks.iter().enumerate() {
        let points = u.get("character_trigger").is_some_and(|e| e.value == tn);
        let want = Some(i) == new_unit;
        if points == want {
            continue;
        }
        let mut new = u.entries.clone();
        if let Some(e) = new.iter_mut().rfind(|e| e.key == "character_trigger") {
            e.value = if want { tn.clone() } else { "65535".into() };
        }
        changes.push(Change::Keys { file: "units.txt".into(), block: i, old: u.entries.clone(), new });
    }
    Ok(Command { name: format!("{} watches {}", t.id(), unit.unwrap_or("nobody")), changes })
}

/// Give trap reactor block `at` weapon `def`: changes its weapon item's
/// `weapon_def`, or makes one (B14).
pub fn set_trap_weapon(map: &MapState, weapons: &[Weapon], at: usize, def: u8) -> Result<Option<Command>, String> {
    let r = map.files.get("reactors.txt").and_then(|f| f.blocks.get(at)).ok_or("no such reactor")?;
    if !weapons.iter().any(|w| w.number == def) {
        return Err(format!("there is no weapon {def}"));
    }
    let current = r.get("trap_weapon").map(|e| e.value.clone()).unwrap_or_default();
    if let Some(i) = find_record(map, "items.txt", &current) {
        let it = &map.files["items.txt"].blocks[i];
        let mut new = it.entries.clone();
        if let Some(e) = new.iter_mut().rfind(|e| e.key == "weapon_def") {
            e.value = def.to_string();
        }
        if new == it.entries {
            return Ok(None);
        }
        return Ok(Some(Command {
            name: format!("{} fires weapon {def}", r.id()),
            changes: vec![Change::Keys { file: "items.txt".into(), block: i, old: it.entries.clone(), new }],
        }));
    }
    let items = map.files.get("items.txt").ok_or("the map has no items.txt")?;
    let iid = format!("i{}", next_number(map, "items.txt", "i"));
    let mut new = r.entries.clone();
    if let Some(e) = new.iter_mut().rfind(|e| e.key == "trap_weapon") {
        e.value = iid.clone();
    }
    Ok(Some(Command {
        name: format!("{} fires weapon {def} ({iid})", r.id()),
        changes: vec![
            Change::AddBlock { file: "items.txt".into(), at: items.blocks.len(), block: trap_item(weapons, def, iid) },
            Change::Keys { file: "reactors.txt".into(), block: at, old: r.entries.clone(), new },
        ],
    }))
}

/// A message reactor's or objective's text: its `message` lines joined
/// by newlines.
pub fn message_text(r: &Block) -> String {
    let lines: Vec<&str> = r.entries.iter().filter(|e| e.key == "message").map(|e| e.value.as_str()).collect();
    lines.join("\n")
}

/// Set message reactor block `at`'s text: one `message` line per line of
/// `text`, each checked like any text; empty lines stay empty, as in the
/// maps (B14).
pub fn set_message(map: &MapState, at: usize, text: &str) -> Result<Option<Command>, String> {
    set_message_in(map, "reactors.txt", at, text)
}

/// Set the `message` lines of block `at` of `file` (a message reactor, or
/// an objective, B15), as `set_message`.
pub fn set_message_in(map: &MapState, file: &str, at: usize, text: &str) -> Result<Option<Command>, String> {
    let r = map.files.get(file).and_then(|f| f.blocks.get(at)).ok_or("no such record")?;
    let field = crate::fields::Field::Text { max: 255 };
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        lines.push(crate::edit::check_value(map, field, line, "").map_err(|e| format!("{} message: {e}", r.id()))?);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    // The lines go where the first one was (at the end when there was none).
    let first = r.entries.iter().position(|e| e.key == "message").unwrap_or(r.entries.len());
    let mut new: Vec<Entry> = r.entries[..first].iter().filter(|e| e.key != "message").cloned().collect();
    new.extend(lines.iter().map(|l| entry("message", l.clone())));
    new.extend(r.entries[first..].iter().filter(|e| e.key != "message").cloned());
    if new == r.entries {
        return Ok(None);
    }
    Ok(Some(Command {
        name: format!("Set {} message", r.id()),
        changes: vec![Change::Keys { file: file.into(), block: at, old: r.entries.clone(), new }],
    }))
}

/// Move a trigger or reactor (block `at` of `file`) by `delta` (B14).
pub fn move_record(map: &MapState, file: &str, at: usize, delta: [i32; 3]) -> Result<Command, String> {
    let b = map.files.get(file).and_then(|f| f.blocks.get(at)).ok_or("no such record")?;
    let p: Vec<i32> = b.get("pos").ok_or("record has no pos")?.value.split(' ').filter_map(|v| v.parse().ok()).collect();
    let np = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
    if map.index(np[0], np[1], np[2]).is_none() {
        return Err(format!("{} {} level {} is off the map", np[0], np[1], np[2]));
    }
    if file == "reactors.txt"
        && let Some(&o) = on_square(map, file, np).iter().find(|&&o| o != at)
    {
        return Err(format!("{} is already on {} {} level {} (one reactor per square)", map.files[file].blocks[o].id(), np[0], np[1], np[2]));
    }
    let mut new = b.entries.clone();
    if let Some(e) = new.iter_mut().rfind(|e| e.key == "pos") {
        e.value = format!("{} {} {}", np[0], np[1], np[2]);
    }
    Ok(Command {
        name: format!("Move {} to {} {} level {}", b.id(), np[0], np[1], np[2]),
        changes: vec![Change::Keys { file: file.into(), block: at, old: b.entries.clone(), new }],
    })
}
