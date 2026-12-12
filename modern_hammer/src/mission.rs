//! Mission setup (EDITOR_FEATURES B17): the briefing and the settings of
//! `mission.txt` (`[briefing main]`, `[mission_data m0]`; DESIGN §4.4).

use crate::edit::{Change, Command, check_value};
use crate::fields::Field;
use crate::map::MapState;
use crate::text::{Block, Entry};

pub const FILE: &str = "mission.txt";

/// The forces the player may take: key, shown name, and for a hero the
/// character type the map must have (the original editor only enables a
/// hero's box then; DESIGN §4.4, confirmed from data and in game).
pub const ALLOW: [(&str, &str, Option<&str>); 12] = [
    ("allow_terminators", "Terminators", None),
    ("allow_tactical_squad", "Tactical Squad", None),
    ("allow_devastator_squad", "Devastator Squad", None),
    ("allow_assault_squad", "Assault Squad", None),
    ("allow_captain", "Captain", Some("captain")),
    ("allow_chaplain", "Chaplain", Some("chaplain")),
    ("allow_apothecary", "Apothecary", Some("apothecary")),
    ("allow_techmarine", "Techmarine", Some("techmarine")),
    ("allow_librarian", "Librarian", Some("librarian")),
    ("allow_vehicle_1", "Vehicle 1", None),
    ("allow_vehicle_2", "Vehicle 2", None),
    ("allow_vehicle_3", "Vehicle 3", None),
];

/// The yes/no settings besides the forces.
pub const FLAGS: [(&str, &str); 2] = [("secure_area", "Secure area"), ("must_leave_map", "Must leave the map")];

/// Longest briefing line written (the longest in the 15 maps is 248
/// characters; what the game allows is **unverified**).
pub const MAX_LINE: usize = 255;

/// The block index of `[kind]` in mission.txt.
fn block(map: &MapState, kind: &str) -> Option<usize> {
    map.files.get(FILE)?.blocks.iter().position(|b| b.kind == kind)
}

/// The mission settings block, if the map has one.
pub fn data(map: &MapState) -> Option<&Block> {
    block(map, "mission_data").map(|i| &map.files[FILE].blocks[i])
}

/// A setting's value ("" when missing).
pub fn value(map: &MapState, key: &str) -> String {
    data(map).and_then(|b| b.get(key)).map(|e| e.value.clone()).unwrap_or_default()
}

/// Whether the map has a character of type `kind` (not deleted).
pub fn has_type(map: &MapState, kind: &str) -> bool {
    map.files.get("units.txt").is_some_and(|f| f.blocks.iter().any(|b| b.get("type").is_some_and(|e| e.value == kind)))
}

/// Set one mission setting (B17), checked: yes/no flags, the turn limit
/// (0–255, 0 = none), the title (at most 254 characters).
pub fn set(map: &MapState, key: &str, value: &str) -> Result<Option<Command>, String> {
    let at = block(map, "mission_data").ok_or("the map has no mission settings")?;
    let b = &map.files[FILE].blocks[at];
    let field = match key {
        "title" => Field::Text { max: 254 },
        "turn_limit" => Field::Int { min: 0, max: 255 },
        "ultramarine_perspective" => Field::Words(&["no", "yes"]),
        k if k.starts_with("allow_") || FLAGS.iter().any(|(f, _)| *f == k) => Field::Words(&["no", "yes"]),
        _ => return Err(format!("{key} is not a mission setting")),
    };
    let old = b.get(key).ok_or_else(|| format!("the mission has no {key}"))?.value.clone();
    let v = check_value(map, field, value, &old).map_err(|e| format!("{key}: {e}"))?;
    if let Some((_, name, Some(kind))) = ALLOW.iter().find(|(k, _, _)| *k == key)
        && v == "yes"
        && !has_type(map, kind)
    {
        return Err(format!("{name}: the map has no {kind} character for the player to take"));
    }
    if v == old {
        return Ok(None);
    }
    let mut new = b.entries.clone();
    if let Some(e) = new.iter_mut().rfind(|e| e.key == key) {
        e.value = v.clone();
    }
    Ok(Some(Command {
        name: format!("Mission {key} = {v}"),
        changes: vec![Change::Keys { file: FILE.into(), block: at, old: b.entries.clone(), new }],
    }))
}

/// The briefing the game shows: its `line` keys joined by newlines.
pub fn briefing(map: &MapState) -> String {
    block(map, "briefing").map_or(String::new(), |i| {
        map.files[FILE].blocks[i].entries.iter().filter(|e| e.key == "line").map(|e| e.value.as_str()).collect::<Vec<_>>().join("\n")
    })
}

/// Set the briefing (B17): one `line` per line of `text`. The editor's
/// own old copy (`editor_briefing`) is left as it is; the game does not
/// read it (DESIGN §4.4).
pub fn set_briefing(map: &MapState, text: &str) -> Result<Option<Command>, String> {
    let at = block(map, "briefing").ok_or("the map has no briefing block")?;
    let b = &map.files[FILE].blocks[at];
    let mut lines = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.chars().count() > MAX_LINE {
            return Err(format!("briefing line {} is longer than {MAX_LINE} characters", n + 1));
        }
        if line.chars().any(|c| c.is_control() || c as u32 > 0xff) {
            return Err(format!("briefing line {}: only Latin-1 characters (no symbols from other alphabets)", n + 1));
        }
        lines.push(line.to_string());
    }
    let first = b.entries.iter().position(|e| e.key == "line").unwrap_or(b.entries.len());
    let mut new: Vec<Entry> = b.entries[..first].iter().filter(|e| e.key != "line").cloned().collect();
    new.extend(lines.iter().map(|l| Entry { key: "line".into(), value: l.clone(), line: 0 }));
    new.extend(b.entries[first..].iter().filter(|e| e.key != "line").cloned());
    if new == b.entries {
        return Ok(None);
    }
    Ok(Some(Command {
        name: "Set the briefing".into(),
        changes: vec![Change::Keys { file: FILE.into(), block: at, old: b.entries.clone(), new }],
    }))
}
