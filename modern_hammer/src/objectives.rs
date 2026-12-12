//! Objectives (EDITOR_FEATURES B15): what the player must do on a square,
//! to a character, to a map object or with an item, and what follows.
//!
//! An objective names its target by number in bytes the converter keeps
//! raw (DESIGN §4.4, from the data of all 15 maps): a character's unit
//! number at file 0x5E (0xFF for no character), an item's number at file
//! 0x4A (2 bytes, little end first). `which` says which map object
//! (1 left wall, 2 right wall, 3 the object in the middle).

use crate::canisters::{canister_at, contents};
use crate::edit::{find_record, Change, Command};
use crate::map::{MapState, ObjectPart};
use crate::records::{raw_bytes, set_raw};
use crate::roster::{next_number, unit_at};
use crate::text::{Block, Entry};

/// What an objective is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Reach the square (with `radius`).
    Square,
    /// A character, by unit number.
    Unit(u32),
    /// A map object on the square: 1 left wall, 2 right wall, 3 middle.
    MapObject(u8),
    /// An item, by item number.
    Item(u32),
}

/// The four kinds, for the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetKind {
    #[default]
    Square,
    Unit,
    MapObject,
    Item,
}

impl TargetKind {
    pub const ALL: [TargetKind; 4] = [TargetKind::Square, TargetKind::Unit, TargetKind::MapObject, TargetKind::Item];

    /// The `kind` word.
    pub fn word(self) -> &'static str {
        match self {
            TargetKind::Square => "square",
            TargetKind::Unit => "unit",
            TargetKind::MapObject => "map_object",
            TargetKind::Item => "item",
        }
    }

    /// Shown name.
    pub fn label(self) -> &'static str {
        match self {
            TargetKind::Square => "Reach a square",
            TargetKind::Unit => "A character",
            TargetKind::MapObject => "A map object",
            TargetKind::Item => "An item",
        }
    }

    /// The usual goal for the kind (in the maps: square 4 of 4 get_to,
    /// unit 6 of 6 kill, item 3 of 3 pick_up, map object 10 of 12 kill).
    pub fn goal(self) -> &'static str {
        match self {
            TargetKind::Square => "get_to",
            TargetKind::Unit | TargetKind::MapObject => "kill",
            TargetKind::Item => "pick_up",
        }
    }
}

impl Target {
    pub fn kind(self) -> TargetKind {
        match self {
            Target::Square => TargetKind::Square,
            Target::Unit(_) => TargetKind::Unit,
            Target::MapObject(_) => TargetKind::MapObject,
            Target::Item(_) => TargetKind::Item,
        }
    }

    /// Shown name, e.g. "character u3".
    pub fn label(self) -> String {
        match self {
            Target::Square => "the square".into(),
            Target::Unit(n) => format!("character u{n}"),
            Target::MapObject(1) => "left wall".into(),
            Target::MapObject(2) => "right wall".into(),
            Target::MapObject(_) => "object in the middle".into(),
            Target::Item(n) => format!("item i{n}"),
        }
    }
}

/// The objective's target, read from its keys and raw bytes.
pub fn target_of(b: &Block) -> Target {
    let raw = raw_bytes(b);
    let byte = |o: usize| raw.get(&o).copied().unwrap_or(0);
    match b.get("kind").map_or("", |e| e.value.as_str()) {
        "unit" => Target::Unit(byte(0x5e) as u32),
        "item" => Target::Item(byte(0x4a) as u32 | (byte(0x4b) as u32) << 8),
        "map_object" => Target::MapObject(b.get("which").and_then(|e| e.value.parse().ok()).unwrap_or(3)),
        _ => Target::Square,
    }
}

/// Whether an objective is in use (not `importance = deleted`).
pub fn in_use(b: &Block) -> bool {
    b.get("importance").is_none_or(|e| e.value != "deleted")
}

/// Everything on `square` an objective can be about, the square first.
pub fn targets_at(map: &MapState, objects: &[Option<ObjectPart>], square: [i32; 3]) -> Vec<Target> {
    let mut out = vec![Target::Square];
    if let Some(u) = unit_at(map, square)
        && let Some(n) = map.files["units.txt"].blocks[u].id().strip_prefix('u').and_then(|n| n.parse::<u32>().ok())
        && n < 255
    {
        out.push(Target::Unit(n));
    }
    if let Some(i) = map.index(square[0], square[1], square[2]) {
        if objects.get(i).is_some_and(Option::is_some) {
            out.push(Target::MapObject(3));
        }
        if map.terrain[i][1].is_some() {
            out.push(Target::MapObject(1));
        }
        if map.terrain[i][2].is_some() {
            out.push(Target::MapObject(2));
        }
    }
    if let Some(c) = canister_at(map, square) {
        for it in contents(map, &map.files["canisters.txt"].blocks[c].id()) {
            if let Some(n) = map.files["items.txt"].blocks[it].id().strip_prefix('i').and_then(|n| n.parse::<u32>().ok()) {
                out.push(Target::Item(n));
            }
        }
    }
    out
}

fn entry(key: &str, value: impl Into<String>) -> Entry {
    Entry { key: key.into(), value: value.into(), line: 0 }
}

fn set(entries: &mut [Entry], key: &str, value: String) {
    if let Some(e) = entries.iter_mut().rfind(|e| e.key == key) {
        e.value = value;
    }
}

/// Write `target` into an objective's keys and raw bytes; `goal` too when
/// the kind changes (to the kind's usual goal).
fn write_target(entries: &mut [Entry], target: Target) -> Result<(), String> {
    let old_kind = entries.iter().rfind(|e| e.key == "kind").map(|e| e.value.clone()).unwrap_or_default();
    let kind = target.kind();
    set(entries, "kind", kind.word().into());
    if old_kind != kind.word() {
        set(entries, "goal", kind.goal().into());
    }
    // `which` matters for map objects only (2 item objectives in the
    // maps hold 3); it is set to 0 when the kind changes to another.
    match target {
        Target::MapObject(w) => set(entries, "which", w.to_string()),
        _ if old_kind != kind.word() => set(entries, "which", "0".into()),
        _ => {}
    }
    let unit = match target {
        Target::Unit(n) => n as u8,
        _ => 0xff,
    };
    set_raw(entries, 0x5e, &[unit])?;
    let item = match target {
        Target::Item(n) => n as u16,
        _ => 0,
    };
    set_raw(entries, 0x4a, &item.to_le_bytes())
}

/// A new objective record (usual values in the maps: primary, anyone,
/// experience 50; radius 1 for a square, else 0; one goal met).
pub fn new_objective(target: Target, pos: [i32; 3], id: String) -> Result<Block, String> {
    let kind = target.kind();
    let mut e = vec![
        entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
        entry("raw_0003", "00"),
        entry("direction", "n"),
        entry("class", "objective"),
        entry("raw_0006", "0000"),
        entry("animation_id", "0"),
        entry("animation_group", "0"),
        entry("raw_000e", "00*38 020000000000000032000000"),
        entry("importance", "primary"),
        entry("kind", kind.word()),
        entry("raw_0042", "000000000000"),
        entry("which", "0"),
        entry("raw_0049", "000000"),
        entry("goal", kind.goal()),
        entry("raw_004d", "00"),
        entry("action_points", "0"),
        entry("radius", if kind == TargetKind::Square { "1" } else { "0" }),
        entry("result", "one_goal"),
        entry("who", "anyone"),
        entry("raw_0053", "00"),
        entry("experience", "50"),
        entry("raw_0056", "0000"),
        entry("alt_destroy", "0"),
        entry("alt_experience", "0"),
        entry("raw_005e", "ff30 00*512"),
        entry("message", ""),
    ];
    write_target(&mut e, target)?;
    Ok(Block { kind: "objective".into(), args: vec![id], line: 0, entries: e, rows: Vec::new() })
}

/// Objectives on `square` (block indices), deleted ones left out.
pub fn on_square(map: &MapState, square: [i32; 3]) -> Vec<usize> {
    let pos = format!("{} {} {}", square[0], square[1], square[2]);
    map.files.get("objectives.txt").map_or(Vec::new(), |f| {
        f.blocks.iter().enumerate().filter(|(_, b)| in_use(b) && b.get("pos").is_some_and(|e| e.value == pos)).map(|(i, _)| i).collect()
    })
}

/// Place a new objective of `kind` on `pos`, about the first thing of that
/// kind there (B15).
pub fn place(map: &MapState, objects: &[Option<ObjectPart>], kind: TargetKind, pos: [i32; 3]) -> Result<Command, String> {
    if map.index(pos[0], pos[1], pos[2]).is_none() {
        return Err(format!("{} {} level {} is off the map", pos[0], pos[1], pos[2]));
    }
    let f = map.files.get("objectives.txt").ok_or("the map has no objectives.txt")?;
    let target = targets_at(map, objects, pos).into_iter().find(|t| t.kind() == kind).ok_or_else(|| {
        format!("there is no {} on this square", match kind {
            TargetKind::Unit => "character (u0–u254)",
            TargetKind::MapObject => "map object or wall",
            TargetKind::Item => "item",
            TargetKind::Square => "square",
        })
    })?;
    let id = format!("ob{}", next_number(map, "objectives.txt", "ob"));
    Ok(Command {
        name: format!("Place objective {id} ({}) at {} {} level {}", target.label(), pos[0], pos[1], pos[2]),
        changes: vec![Change::AddBlock { file: "objectives.txt".into(), at: f.blocks.len(), block: new_objective(target, pos, id)? }],
    })
}

/// Make objective block `at` about `target`, which must be on its square.
pub fn set_target(map: &MapState, objects: &[Option<ObjectPart>], at: usize, target: Target) -> Result<Option<Command>, String> {
    let b = map.files.get("objectives.txt").and_then(|f| f.blocks.get(at)).ok_or("no such objective")?;
    let p: Vec<i32> = b.get("pos").ok_or("objective has no pos")?.value.split(' ').filter_map(|v| v.parse().ok()).collect();
    if p.len() != 3 || !targets_at(map, objects, [p[0], p[1], p[2]]).contains(&target) {
        return Err(format!("{} is not on {}'s square", target.label(), b.id()));
    }
    let mut new = b.entries.clone();
    write_target(&mut new, target)?;
    if new == b.entries {
        return Ok(None);
    }
    Ok(Some(Command {
        name: format!("{} is about {}", b.id(), target.label()),
        changes: vec![Change::Keys { file: "objectives.txt".into(), block: at, old: b.entries.clone(), new }],
    }))
}

/// Move objective block `at` by `delta` (B15). One about a character or
/// an item moves with it instead.
pub fn move_objective(map: &MapState, objects: &[Option<ObjectPart>], at: usize, delta: [i32; 3]) -> Result<Command, String> {
    let b = map.files.get("objectives.txt").and_then(|f| f.blocks.get(at)).ok_or("no such objective")?;
    let target = target_of(b);
    if matches!(target, Target::Unit(_) | Target::Item(_)) {
        return Err(format!("{} is about {}: it moves with it", b.id(), target.label()));
    }
    let mut cmd = crate::links::move_record(map, "objectives.txt", at, delta)?;
    if let Target::MapObject(_) = target
        && let Some(Change::Keys { new, .. }) = cmd.changes.first()
        && let Some(np) = new.iter().rfind(|e| e.key == "pos").map(|e| e.value.clone())
    {
        let q: Vec<i32> = np.split(' ').filter_map(|v| v.parse().ok()).collect();
        if !targets_at(map, objects, [q[0], q[1], q[2]]).contains(&target) {
            cmd.name.push_str(&format!(" (note: no {} there)", target.label()));
        }
    }
    Ok(cmd)
}

/// Changes that keep objectives about unit or item number `n` on
/// `new_pos` when it moves (B15): `holder` is "unit" or "item".
pub fn follow(map: &MapState, holder: &str, n: u32, new_pos: [i32; 3]) -> Vec<Change> {
    let Some(f) = map.files.get("objectives.txt") else { return Vec::new() };
    let pos = format!("{} {} {}", new_pos[0], new_pos[1], new_pos[2]);
    let mut out = Vec::new();
    for (i, b) in f.blocks.iter().enumerate() {
        let about = match target_of(b) {
            Target::Unit(u) => holder == "unit" && u == n,
            Target::Item(it) => holder == "item" && it == n,
            _ => false,
        };
        if !about || !in_use(b) || b.get("pos").is_some_and(|e| e.value == pos) {
            continue;
        }
        let mut new = b.entries.clone();
        set(&mut new, "pos", pos.clone());
        out.push(Change::Keys { file: "objectives.txt".into(), block: i, old: b.entries.clone(), new });
    }
    out
}

/// Objectives about unit or item `id` (e.g. "u3", "i12"): block indices.
pub fn about(map: &MapState, id: &str) -> Vec<usize> {
    let want = if let Some(n) = id.strip_prefix('u').and_then(|n| n.parse().ok()) {
        Target::Unit(n)
    } else if let Some(n) = id.strip_prefix('i').and_then(|n| n.parse().ok()) {
        Target::Item(n)
    } else {
        return Vec::new();
    };
    map.files.get("objectives.txt").map_or(Vec::new(), |f| {
        f.blocks.iter().enumerate().filter(|(_, b)| in_use(b) && target_of(b) == want).map(|(i, _)| i).collect()
    })
}

/// The block index of objective `id`.
pub fn objective_block(map: &MapState, id: &str) -> Option<usize> {
    find_record(map, "objectives.txt", id)
}
