//! Changes to the map, and undo / redo (EDITOR_FEATURES.md B2).
//!
//! Every edit is a [`Command`]: a name and a list of small [`Change`]s.
//! A command is done, undone and redone as a whole. The [`History`] keeps
//! the commands and knows whether the map differs from its last save.

use crate::{fields, objectives, tileset, vehicles};
use crate::fields::Field;
use crate::map::{MapState, PlacedObject, TileRef};
use crate::text::{Block, Entry};
use crate::tileset::Tileset;

/// One small change. Each holds what was there before, so it can be
/// reversed.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// One terrain slot (0 floor, 1 left wall, 2 right wall) of one square
    /// (index as in `MapState::terrain`).
    Tile { index: usize, slot: usize, old: Option<TileRef>, new: Option<TileRef> },
    /// An object put into `MapState::objects` at `at`.
    AddObject { at: usize, object: PlacedObject },
    /// The object at `at` taken out of `MapState::objects`.
    RemoveObject { at: usize, object: PlacedObject },
    /// The keys of block `block` of record file `file` replaced (B6).
    Keys { file: String, block: usize, old: Vec<Entry>, new: Vec<Entry> },
    /// A block put into record file `file` at `at` (B6, undo of delete).
    AddBlock { file: String, at: usize, block: Block },
    /// The block at `at` taken out of record file `file` (B6).
    RemoveBlock { file: String, at: usize, block: Block },
}

impl Change {
    fn reversed(&self) -> Change {
        match self {
            Change::Tile { index, slot, old, new } => Change::Tile { index: *index, slot: *slot, old: *new, new: *old },
            Change::AddObject { at, object } => Change::RemoveObject { at: *at, object: object.clone() },
            Change::RemoveObject { at, object } => Change::AddObject { at: *at, object: object.clone() },
            Change::Keys { file, block, old, new } => {
                Change::Keys { file: file.clone(), block: *block, old: new.clone(), new: old.clone() }
            }
            Change::AddBlock { file, at, block } => Change::RemoveBlock { file: file.clone(), at: *at, block: block.clone() },
            Change::RemoveBlock { file, at, block } => Change::AddBlock { file: file.clone(), at: *at, block: block.clone() },
        }
    }

    /// Make the change. Panics if the map is not in the state the change
    /// expects: that would be a bug in the editor, not a user mistake.
    fn apply(&self, map: &mut MapState) {
        match self {
            Change::Tile { index, slot, old, new } => {
                let s = &mut map.terrain[*index][*slot];
                assert_eq!(s, old, "tile change on square {index} slot {slot}: map does not hold the expected tile");
                *s = *new;
            }
            Change::AddObject { at, object } => map.objects.insert(*at, object.clone()),
            Change::RemoveObject { at, object } => {
                let o = map.objects.remove(*at);
                assert_eq!(o.id, object.id, "remove object at {at}: map holds another object");
            }
            Change::Keys { file, block, old, new } => {
                map.edited.insert(file.clone());
                let b = &mut map.files.get_mut(file).expect("record file").blocks[*block];
                assert_eq!(&b.entries, old, "{file} block {block}: map does not hold the expected keys");
                b.entries = new.clone();
            }
            Change::AddBlock { file, at, block } => {
                map.edited.insert(file.clone());
                map.files.get_mut(file).expect("record file").blocks.insert(*at, block.clone());
            }
            Change::RemoveBlock { file, at, block } => {
                map.edited.insert(file.clone());
                let b = map.files.get_mut(file).expect("record file").blocks.remove(*at);
                assert_eq!(&b, block, "{file}: remove block {at}: map holds another block");
            }
        }
    }
}

/// One edit, as the user sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    /// Shown in the Edit menu, e.g. "Paint 12 tiles".
    pub name: String,
    pub changes: Vec<Change>,
}

impl Command {
    fn apply(&self, map: &mut MapState) {
        for c in &self.changes {
            c.apply(map);
        }
    }

    fn unapply(&self, map: &mut MapState) {
        for c in self.changes.iter().rev() {
            c.reversed().apply(map);
        }
    }
}

/// Done and undone commands, and where the last save was.
#[derive(Debug, Default)]
pub struct History {
    done: Vec<Command>,
    undone: Vec<Command>,
    /// `done.len()` at the last save or load; `None` when that state can
    /// no longer be reached (a new command after undoing past it).
    saved_at: Option<usize>,
}

impl History {
    /// An empty history; the map counts as saved.
    pub fn new() -> Self {
        History { done: Vec::new(), undone: Vec::new(), saved_at: Some(0) }
    }

    /// Do `cmd` on the map and keep it. If the map is then invalid (an
    /// object part on a square that already has one, or off the map), the
    /// command is taken back and the reason returned.
    pub fn run(&mut self, map: &mut MapState, ts: &Tileset, cmd: Command) -> Result<(), String> {
        cmd.apply(map);
        if let Err(e) = map.object_layer(ts) {
            cmd.unapply(map);
            return Err(format!("{}: {}", cmd.name, e.message));
        }
        if self.saved_at.is_some_and(|s| s > self.done.len()) {
            self.saved_at = None;
        }
        self.done.push(cmd);
        self.undone.clear();
        Ok(())
    }

    /// Undo the last command; its name, or `None` if there is none.
    pub fn undo(&mut self, map: &mut MapState) -> Option<String> {
        let cmd = self.done.pop()?;
        cmd.unapply(map);
        let name = cmd.name.clone();
        self.undone.push(cmd);
        Some(name)
    }

    /// Redo the last undone command; its name, or `None` if there is none.
    pub fn redo(&mut self, map: &mut MapState) -> Option<String> {
        let cmd = self.undone.pop()?;
        cmd.apply(map);
        let name = cmd.name.clone();
        self.done.push(cmd);
        Some(name)
    }

    /// Name of the command Undo would take back.
    pub fn undo_name(&self) -> Option<&str> {
        self.done.last().map(|c| c.name.as_str())
    }

    /// Name of the command Redo would do again.
    pub fn redo_name(&self) -> Option<&str> {
        self.undone.last().map(|c| c.name.as_str())
    }

    /// The map was saved: its current state is the saved one.
    pub fn mark_saved(&mut self) {
        self.saved_at = Some(self.done.len());
    }

    /// Whether the map differs from its last save (or load).
    pub fn changed(&self) -> bool {
        self.saved_at != Some(self.done.len())
    }
}

/// The command that puts `tile` (or nothing, `None`) into one terrain
/// layer of one cell (B1). `Ok(None)` when the cell already holds it.
/// Refused: a cell off the map, the object layer (B3), a tile of another
/// layer or without a terrain code, and clearing a level-0 floor (the
/// bottom floor can only be replaced; user decision, EDITOR_FEATURES B).
pub fn paint(
    map: &MapState,
    ts: &Tileset,
    cell: [i32; 3],
    layer: tileset::Layer,
    tile: Option<TileRef>,
) -> Result<Option<Command>, String> {
    let [x, y, level] = cell;
    let index = map.index(x, y, level).ok_or_else(|| format!("x {x} y {y} level {level} is not on the map"))?;
    let slot = layer.index();
    if slot > 2 {
        return Err("objects are placed with the Objects mode (B3), not painted".into());
    }
    let name = match tile {
        Some(t) => {
            let info = ts.tiles.get(t as usize).ok_or_else(|| format!("tile {t} is not in tileset {}", ts.name))?;
            if info.layer != layer || info.code.is_none() {
                return Err(format!("{} is not a {} tile", info.name, layer.name()));
            }
            info.name.clone()
        }
        None if layer == tileset::Layer::Floor && level == 0 => {
            return Err("the level-0 floor can only be replaced, not cleared".into());
        }
        None => String::new(),
    };
    let old = map.terrain[index][slot];
    if old == tile {
        return Ok(None);
    }
    let what = if tile.is_some() { format!("Paint {name}") } else { format!("Clear {}", layer.name()) };
    Ok(Some(Command {
        name: format!("{what} at {x} {y} level {level}"),
        changes: vec![Change::Tile { index, slot, old, new: tile }],
    }))
}

/// Object tiles that can be placed (B3): the first part of every
/// multi-square object (the lowest tile number in its ring of parts, as
/// the converter stores it) and every one-square object. In tile order.
pub fn object_first_parts(ts: &Tileset) -> Vec<usize> {
    let mut out = Vec::new();
    for (n, t) in ts.tiles.iter().enumerate() {
        if t.layer != tileset::Layer::Object || t.sheet.is_none() {
            continue;
        }
        // Follow the ring; `n` is a first part if no tile in it is lower.
        let (mut cur, mut steps, mut first) = (n, 0, true);
        while let Some((next, _)) = ts.tile(cur).next_part {
            if next == n {
                break;
            }
            if next < n {
                first = false;
                break;
            }
            cur = next;
            steps += 1;
            if steps > 1000 {
                first = false; // a chain that never closes: not offered
                break;
            }
        }
        if first {
            out.push(n);
        }
    }
    out
}

/// The next free object id: `o` and one more than the highest number used.
pub fn next_object_id(map: &MapState) -> String {
    let top = map.objects.iter().filter_map(|o| o.id.strip_prefix('o')?.parse::<u32>().ok()).max().unwrap_or(0);
    format!("o{}", top + 1)
}

/// Place object `tile` with its first part at `pos` (B3). Whether its
/// parts fit is checked when the command runs (`History::run`).
pub fn place_object(map: &MapState, ts: &Tileset, tile: TileRef, pos: [i32; 3]) -> Result<Command, String> {
    let t = ts.tiles.get(tile as usize).ok_or_else(|| format!("tile {tile} is not in tileset {}", ts.name))?;
    if t.layer != tileset::Layer::Object {
        return Err(format!("{} is not an object", t.name));
    }
    map.index(pos[0], pos[1], pos[2]).ok_or_else(|| format!("{pos:?} is not on the map"))?;
    let object = PlacedObject { id: next_object_id(map), tile, pos, expand: true, line: 0 };
    Ok(Command {
        name: format!("Place {} ({}) at {} {} level {}", t.name, object.id, pos[0], pos[1], pos[2]),
        changes: vec![Change::AddObject { at: map.objects.len(), object }],
    })
}

/// Move object number `at` by `delta` (x, y, level) as one piece (B3).
pub fn move_object(map: &MapState, at: usize, delta: [i32; 3]) -> Command {
    let object = map.objects[at].clone();
    let mut moved = object.clone();
    for k in 0..3 {
        moved.pos[k] += delta[k];
    }
    let p = moved.pos;
    Command {
        name: format!("Move {} to {} {} level {}", object.id, p[0], p[1], p[2]),
        changes: vec![Change::RemoveObject { at, object }, Change::AddObject { at, object: moved }],
    }
}

/// Delete object number `at` with all its parts (B3).
pub fn delete_object(map: &MapState, at: usize) -> Command {
    let object = map.objects[at].clone();
    Command { name: format!("Delete {}", object.id), changes: vec![Change::RemoveObject { at, object }] }
}

// ---------------------------------------------------------------------------
// Records (B6)

/// The block of record file `file` with id `id`: its place in the file.
pub fn find_record(map: &MapState, file: &str, id: &str) -> Option<usize> {
    map.files.get(file)?.blocks.iter().position(|b| b.id() == id)
}

/// Check `value` for a key edited as `field`, whose value is now `old`;
/// the value as it will be written (spaces tidied), or why it is refused.
/// A link may keep naming a missing record it already named (maps 3 and
/// 12 have such links from the original data, B6).
pub fn check_value(map: &MapState, field: Field, value: &str, old: &str) -> Result<String, String> {
    if let Field::Text { max } = field {
        return check_text(value.trim(), max);
    }
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let exists = |file: &str, id: &str| old.split(' ').any(|o| o == id) || find_record(map, file, id).is_some();
    match field {
        Field::ReadOnly => Err("this key cannot be edited (yet)".into()),
        Field::Int { min, max } => match value.parse::<i64>() {
            Ok(v) if (min..=max).contains(&v) => Ok(v.to_string()),
            _ => Err(format!("`{value}` is not a whole number from {min} to {max}")),
        },
        Field::Words(words) => {
            // A number the converter has no word for stays a number (0–255:
            // these keys are one byte in the game's records).
            if words.contains(&value.as_str()) || value.parse::<u8>().is_ok() {
                Ok(value)
            } else {
                Err(format!("`{value}` is not one of: {} (or a number 0–255)", words.join(", ")))
            }
        }
        Field::Text { .. } => unreachable!(),
        Field::NumberSlots { slots, max } => {
            let parts: Vec<&str> = value.split(' ').collect();
            if parts.len() != slots || !parts.iter().all(|p| *p == "-" || p.parse::<i64>().is_ok_and(|v| (0..=max).contains(&v))) {
                return Err(format!("needs exactly {slots} places, each a number 0–{max} or `-`"));
            }
            Ok(value)
        }
        Field::Square => {
            if value == "-" {
                return Ok(value);
            }
            let n: Vec<i32> = value.split(',').filter_map(|t| t.trim().parse().ok()).collect();
            if n.len() != 3 || value.split(',').count() != 3 {
                return Err(format!("`{value}` is not `x,y,level` or `-`"));
            }
            if map.index(n[0], n[1], n[2]).is_none() {
                return Err(format!("{} {} level {} is not on the map", n[0], n[1], n[2]));
            }
            Ok(format!("{},{},{}", n[0], n[1], n[2]))
        }
        Field::Pos => {
            let n: Vec<i32> = value.split(' ').filter_map(|t| t.parse().ok()).collect();
            if n.len() != 3 || value.split(' ').count() != 3 {
                return Err(format!("`{value}` is not `x y level`"));
            }
            if map.index(n[0], n[1], n[2]).is_none() {
                return Err(format!("{} {} level {} is not on the map", n[0], n[1], n[2]));
            }
            Ok(format!("{} {} {}", n[0], n[1], n[2]))
        }
        Field::Link { file, none } => {
            if (none && value == "none") || exists(file, &value) {
                Ok(value)
            } else {
                Err(format!("`{value}` is not a record in {file}"))
            }
        }
        Field::LinkList { file, max } => {
            if value == "none" || value.is_empty() {
                return Ok("none".into());
            }
            let ids: Vec<&str> = value.split(' ').collect();
            if ids.len() > max {
                return Err(format!("at most {max} links"));
            }
            match ids.iter().find(|id| !exists(file, id)) {
                Some(id) => Err(format!("`{id}` is not a record in {file}")),
                None => Ok(value),
            }
        }
        Field::LinkSlots { file, slots, empty } => {
            let ids: Vec<&str> = value.split(' ').collect();
            if ids.len() != slots {
                return Err(format!("needs exactly {slots} places (`{empty}` = empty)"));
            }
            match ids.iter().find(|id| **id != empty && !exists(file, id)) {
                Some(id) => Err(format!("`{id}` is not a record in {file}")),
                None => Ok(value),
            }
        }
    }
}

/// A text key: kept as typed apart from the ends; Latin-1 only, with room
/// for the end mark.
fn check_text(value: &str, max: usize) -> Result<String, String> {
    if !value.chars().all(|c| (c as u32) < 256 && c != '\0' && c != '\n') {
        return Err("only Latin-1 letters can be stored".into());
    }
    if value.is_empty() {
        return Ok("(empty)".into());
    }
    if value.chars().count() > max {
        return Err(format!("too long: {} letters, at most {max}", value.chars().count()));
    }
    Ok(value.to_string())
}

/// Set key `key` of block `block` of record file `file` to `value` (B6).
/// `Ok(None)` if it already holds that value. A changed text also drops
/// its `<key>_leftover` (old bytes after the end mark, MAP_FORMAT §8).
pub fn set_key(map: &MapState, file: &str, block: usize, key: &str, value: &str) -> Result<Option<Command>, String> {
    let kind = fields::block_kind(file).ok_or_else(|| format!("{file} is not a record file"))?;
    let b = map.files.get(file).and_then(|f| f.blocks.get(block)).ok_or_else(|| format!("{file} has no block {block}"))?;
    if fields::managed(kind, key) {
        return Err(format!("{} {key}: squad membership is changed in Units mode", b.id()));
    }
    let premade = "premade_reinforcement";
    if kind == "reactor" && key == "type" && (value == premade || b.get("type").is_some_and(|e| e.value == premade)) {
        return Err(format!("{} type: premade reinforcements come and go with their squads (Units mode)", b.id()));
    }
    let field = fields::field(kind, key);
    let at = b.entries.iter().rposition(|e| e.key == key).ok_or_else(|| format!("{} has no key {key}", b.id()))?;
    let value = check_value(map, field, value, &b.entries[at].value).map_err(|e| format!("{} {key}: {e}", b.id()))?;
    if b.entries[at].value == value {
        return Ok(None);
    }
    let mut new = b.entries.clone();
    new[at].value = value.clone();
    if matches!(field, Field::Text { .. }) {
        let leftover = format!("{key}_leftover");
        new.retain(|e| e.key != leftover);
    }
    Ok(Some(Command {
        name: format!("Set {} {key} = {value}", b.id()),
        changes: vec![Change::Keys { file: file.into(), block, old: b.entries.clone(), new }],
    }))
}

/// The ids a link key holds, with the field that describes it.
pub fn link_ids(field: Field, value: &str) -> Vec<&str> {
    match field {
        Field::Link { .. } | Field::LinkList { .. } | Field::LinkSlots { .. } => {
            value.split(' ').filter(|t| !matches!(*t, "none" | "-" | "")).collect()
        }
        _ => Vec::new(),
    }
}

/// The file a link field points into.
pub fn link_file(field: Field) -> Option<&'static str> {
    match field {
        Field::Link { file, .. } | Field::LinkList { file, .. } | Field::LinkSlots { file, .. } => Some(file),
        _ => None,
    }
}

/// Delete block `block` of record file `file` (B6), with what goes with
/// it: for a unit, vehicle or canister the items it holds. Every link to
/// a deleted record is cleared. Returns the command and, in plain words,
/// what else it changes (empty if nothing refers to the record).
pub fn delete_record(map: &MapState, file: &str, block: usize) -> Result<(Command, Vec<String>), String> {
    let kind = fields::block_kind(file).ok_or_else(|| format!("{file} is not a record file"))?;
    let b = map.files.get(file).and_then(|f| f.blocks.get(block)).ok_or_else(|| format!("{file} has no block {block}"))?;
    let id = b.id();
    if kind == "reactor"
        && b.get("type").is_some_and(|e| e.value == "premade_reinforcement")
        && let Some(n) = id.strip_prefix('r')
        && let Some(sq) = map.files.get("squads.txt").and_then(|f| f.blocks.iter().find(|s| s.get("reactor").is_some_and(|e| e.value == n)))
    {
        return Err(format!("{id} is the premade reinforcement of squad {}; it goes with the squad", sq.id()));
    }
    if kind == "reactor"
        && b.get("type").is_some_and(|e| e.value == "premade_reinforcement")
        && let Some(n) = b.get("premade_vehicle").map(|e| e.value.clone()).filter(|n| n != "255")
        && find_record(map, "vehicles.txt", &format!("v{n}")).is_some()
    {
        return Err(format!("{id} is the premade reinforcement of vehicle v{n}; it goes with the vehicle"));
    }
    let mut notes = Vec::new();
    // Everything that goes: (file, block index).
    let mut gone: Vec<(String, usize)> = vec![(file.to_string(), block)];
    // A vehicle's weapons, ammo and reactor go with it (B12).
    if kind == "vehicle" {
        let (w, a) = crate::vehicles::slots(b);
        for it in w.iter().chain(a.iter()).flatten() {
            if let Some(i) = find_record(map, "items.txt", it)
                && !gone.iter().any(|(f, g)| f == "items.txt" && *g == i)
            {
                notes.push(format!("{it}: weapon or ammo of {id}, deleted with it"));
                gone.push(("items.txt".into(), i));
            }
        }
        if let Some(r) = vehicles::reactor_of(map, &id) {
            notes.push(format!("{}: premade reinforcement of {id}, deleted with it", map.files["reactors.txt"].blocks[r].id()));
            gone.push(("reactors.txt".into(), r));
        }
    }
    // A trap's weapon is an item of its own (B14): it goes too, unless
    // another reactor uses it.
    if kind == "reactor"
        && let Some(w) = b.get("trap_weapon").map(|e| e.value.clone()).filter(|w| w != "none")
        && let Some(i) = find_record(map, "items.txt", &w)
    {
        let shared = map.files[file].blocks.iter().enumerate().any(|(j, o)| j != block && o.get("trap_weapon").is_some_and(|e| e.value == w));
        if !shared {
            notes.push(format!("{w}: weapon of trap {id}, deleted with it"));
            gone.push(("items.txt".into(), i));
        }
    }
    // Units and items name triggers by number, not by link (B14).
    let trigger_no = (kind == "trigger").then(|| id.strip_prefix('t').unwrap_or("").to_string());
    let holder = match kind {
        "unit" => Some(("unit", "u")),
        "vehicle" => Some(("vehicle", "v")),
        "canister" => Some(("canister", "c")),
        _ => None,
    };
    if let Some((hk, prefix)) = holder
        && let Some(n) = id.strip_prefix(prefix)
        && let Some(items) = map.files.get("items.txt")
    {
        for (i, it) in items.blocks.iter().enumerate() {
            let holds = it.get("holder_kind").is_some_and(|e| e.value == hk)
                && it.get("holder_index").is_some_and(|e| e.value == n)
                && it.get("type").is_none_or(|e| e.value != "deleted");
            if holds {
                notes.push(format!("{}: held by {id}, deleted with it", it.id()));
                gone.push(("items.txt".into(), i));
            }
        }
    }
    // Objectives about a character or item that goes, go too (B15).
    let mut about = Vec::new();
    for (f, i) in &gone {
        if f == "units.txt" || f == "items.txt" {
            let gid = map.files[f].blocks[*i].id();
            for o in objectives::about(map, &gid) {
                if !gone.iter().chain(about.iter()).any(|(g, j)| g == "objectives.txt" && *j == o) {
                    notes.push(format!("{}: about {gid}, deleted with it", map.files["objectives.txt"].blocks[o].id()));
                    about.push(("objectives.txt".to_string(), o));
                }
            }
        }
    }
    gone.extend(about);
    let gone_ids: Vec<(String, String)> =
        gone.iter().map(|(f, i)| (f.clone(), map.files[f].blocks[*i].id())).collect();
    let mut changes = Vec::new();
    // Clear links in the blocks that stay.
    let mut names: Vec<&String> = map.files.keys().collect();
    names.sort();
    for name in names {
        let Some(bk) = fields::block_kind(name) else { continue };
        for (i, other) in map.files[name].blocks.iter().enumerate() {
            if gone.iter().any(|(f, g)| f == name && *g == i) {
                continue;
            }
            let mut new = other.entries.clone();
            for e in new.iter_mut() {
                let field = fields::field(bk, &e.key);
                let Some(target) = link_file(field) else { continue };
                let hit = |t: &str| gone_ids.iter().any(|(f, g)| f == target && g == t);
                if !link_ids(field, &e.value).into_iter().any(hit) {
                    continue;
                }
                notes.push(format!("{} {}: link removed", other.id(), e.key));
                e.value = match field {
                    Field::Link { .. } => "none".into(),
                    Field::LinkList { .. } => {
                        let kept: Vec<&str> = e.value.split(' ').filter(|t| !hit(t)).collect();
                        if kept.is_empty() { "none".into() } else { kept.join(" ") }
                    }
                    Field::LinkSlots { empty, .. } => {
                        e.value.split(' ').map(|t| if hit(t) { empty } else { t }).collect::<Vec<_>>().join(" ")
                    }
                    _ => unreachable!(),
                };
            }
            if let Some(n) = &trigger_no {
                let (keys, none): (&[&str], &str) = match name.as_str() {
                    "units.txt" => (&["character_trigger"], "65535"),
                    "items.txt" => (&["key_trigger", "item_trigger"], "255"),
                    _ => (&[], ""),
                };
                for e in new.iter_mut().filter(|e| keys.contains(&e.key.as_str()) && e.value == *n) {
                    notes.push(format!("{} {}: no longer names {id}", other.id(), e.key));
                    e.value = none.into();
                }
            }
            if new != other.entries {
                changes.push(Change::Keys { file: name.clone(), block: i, old: other.entries.clone(), new });
            }
        }
    }
    // Remove the blocks, last first so the earlier places stay right.
    gone.sort_by(|a, b| (&a.0, std::cmp::Reverse(a.1)).cmp(&(&b.0, std::cmp::Reverse(b.1))));
    for (f, i) in gone {
        changes.push(Change::RemoveBlock { file: f.clone(), at: i, block: map.files[&f].blocks[i].clone() });
    }
    let name = if notes.is_empty() { format!("Delete {id}") } else { format!("Delete {id} ({} more changes)", notes.len()) };
    Ok((Command { name, changes }, notes))
}
