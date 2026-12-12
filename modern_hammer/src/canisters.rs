//! Items and canisters (EDITOR_FEATURES B13): items lie on the map in
//! canisters (single item, pile, box, dead body). Pictures follow the
//! original rules (DESIGN §4.4, "A canister's picture").

use std::path::Path;
use crate::fields::DIRECTIONS;
use crate::edit::{Change, Command, find_record};
use crate::map::MapState;
use crate::roster::next_number;
use crate::text::{self, Block, Entry};

/// A weapon from `rules/weapons.txt`: its number, name, ammo type and
/// clip size (`None` where the file says `unset` or 255).
#[derive(Debug, Clone)]
pub struct Weapon {
    pub number: u8,
    pub name: String,
    pub ammo: Option<u8>,
    pub clip_size: Option<u32>,
}

/// The weapons the game reads (the first 88).
pub fn load_weapons(rules_dir: &Path) -> Result<Vec<Weapon>, String> {
    let f = text::read(&rules_dir.join("weapons.txt")).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for b in f.blocks.iter().filter(|b| b.kind == "weapon") {
        let Ok(number) = b.id().parse::<u8>() else { continue };
        if number >= 88 {
            continue;
        }
        let v = |k: &str| b.get(k).map(|e| e.value.clone()).unwrap_or_default();
        out.push(Weapon {
            number,
            name: v("name"),
            ammo: v("ammo_type").parse::<u8>().ok().filter(|&a| a != 255),
            clip_size: v("clip_size").parse::<u32>().ok(),
        });
    }
    if out.is_empty() {
        return Err(format!("{}: no weapons", rules_dir.join("weapons.txt").display()));
    }
    Ok(out)
}

/// The shots in a full clip of this ammo type: the clip size of the
/// first weapon using it; missiles (no weapon with a clip) hold the
/// missile launcher's 5 (DESIGN §4.4, from the data).
pub fn clip_shots(weapons: &[Weapon], ammo: u8) -> u32 {
    weapons
        .iter()
        .find(|w| w.ammo == Some(ammo) && w.clip_size.is_some_and(|c| c > 0))
        .and_then(|w| w.clip_size)
        .unwrap_or_else(|| weapons.iter().find(|w| w.ammo == Some(18)).and_then(|w| w.clip_size).unwrap_or(5))
}

/// What can be dropped: the item `type` word and its `weapon_def`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewItem {
    pub kind: ItemKind,
    pub def: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Weapon,
    Grenade,
    Medipack,
    Scanner,
    Clip,
    /// Door keys 8–10 (key 7's picture depends on its trigger, unread).
    Key(u8),
}

impl ItemKind {
    pub const ALL: [ItemKind; 8] = [
        ItemKind::Weapon,
        ItemKind::Grenade,
        ItemKind::Clip,
        ItemKind::Medipack,
        ItemKind::Scanner,
        ItemKind::Key(8),
        ItemKind::Key(9),
        ItemKind::Key(10),
    ];

    pub fn word(self) -> String {
        match self {
            ItemKind::Weapon => "weapon".into(),
            ItemKind::Grenade => "grenade".into(),
            ItemKind::Medipack => "medipack".into(),
            ItemKind::Scanner => "scanner".into(),
            ItemKind::Clip => "clip".into(),
            ItemKind::Key(n) => format!("door_key_{n}"),
        }
    }

    /// Whether it needs a weapon / ammo number.
    pub fn has_def(self) -> bool {
        matches!(self, ItemKind::Weapon | ItemKind::Grenade | ItemKind::Clip)
    }

    /// The choices for `def`: (number, label).
    pub fn defs(self, weapons: &[Weapon]) -> Vec<(u8, String)> {
        match self {
            ItemKind::Weapon => weapons
                .iter()
                .filter(|w| w.number < 62 || (72..78).contains(&w.number))
                .filter(|w| !(56..62).contains(&w.number))
                .map(|w| (w.number, w.name.clone()))
                .collect(),
            ItemKind::Grenade => weapons.iter().filter(|w| (62..72).contains(&w.number)).map(|w| (w.number, w.name.clone())).collect(),
            ItemKind::Clip => (0..24u8)
                .map(|a| {
                    let users: Vec<&str> = weapons.iter().filter(|w| w.ammo == Some(a)).map(|w| w.name.as_str()).take(2).collect();
                    (a, format!("ammo {a}: {}", users.join(", ")))
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// An item's picture in `can.obj` (FUN_00425460): `None` for one with
/// no picture.
pub fn item_picture(item: &Block) -> Option<u32> {
    let v = |k: &str| item.get(k).map(|e| e.value.as_str()).unwrap_or("");
    let def: u32 = v("weapon_def").parse().ok()?;
    match v("type") {
        "weapon" => Some(if v("ultra_equipment") == "0" { def + 55 } else { def }),
        "clip" => Some(def + 109),
        "medipack" => Some(143),
        "scanner" => Some(144),
        "door_key_8" => Some(180),
        "door_key_9" => Some(179),
        "door_key_10" => Some(178),
        _ => None,
    }
}

/// A grenade's picture: its ammo type + 109 (the byte read is probably
/// the ammo type: DESIGN §4.4, unverified).
pub fn grenade_picture(weapons: &[Weapon], def: u32) -> Option<u32> {
    weapons.iter().find(|w| w.number as u32 == def).and_then(|w| w.ammo).map(|a| a as u32 + 109)
}

/// The picture of any item, grenades included.
pub fn picture(weapons: &[Weapon], item: &Block) -> Option<u32> {
    if item.get("type").is_some_and(|e| e.value == "grenade") {
        return grenade_picture(weapons, item.get("weapon_def")?.value.parse().ok()?);
    }
    item_picture(item)
}

/// Facing 0–7 from a `direction` value (a word or a number).
pub fn facing(value: &str) -> u32 {
    DIRECTIONS.iter().position(|d| *d == value).map(|p| p as u32).or_else(|| value.parse().ok()).unwrap_or(0) % 8
}

/// The canister's type and picture after a change (FUN_0040ABB0):
/// `kind` its type word, `n` the number of items, `first` the first
/// item's picture. Returns (type, picture), or `None` for a type with
/// no picture rule.
pub fn canister_picture(kind: &str, body_type: u32, face: u32, n: usize, first: Option<u32>) -> Option<(&'static str, u32)> {
    match kind {
        "single_item" | "pile" => match n {
            0 | 1 => Some(("single_item", first.unwrap_or(0))),
            2 | 3 => Some(("pile", 147)),
            _ => Some(("pile", 148)),
        },
        "dead_body" => Some(("dead_body", if body_type < 3 { 159 } else { 157 } + 8 * body_type + face)),
        "box" => Some(("box", 149 + face)),
        _ => None,
    }
}

/// The items (block indices in `items.txt`) held by canister `id`.
pub fn contents(map: &MapState, id: &str) -> Vec<usize> {
    let Some(n) = id.strip_prefix('c') else { return Vec::new() };
    let Some(items) = map.files.get("items.txt") else { return Vec::new() };
    items
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            it.get("holder_kind").is_some_and(|e| e.value == "canister")
                && it.get("holder_index").is_some_and(|e| e.value == n)
                && it.get("type").is_none_or(|e| e.value != "deleted")
        })
        .map(|(i, _)| i)
        .collect()
}

/// The canister (block in `canisters.txt`) on this square, if any.
pub fn canister_at(map: &MapState, square: [i32; 3]) -> Option<usize> {
    let pos = format!("{} {} {}", square[0], square[1], square[2]);
    map.files.get("canisters.txt")?.blocks.iter().position(|b| {
        b.get("pos").is_some_and(|e| e.value == pos) && b.get("type").is_none_or(|e| e.value != "deleted")
    })
}

fn entry(key: &str, value: impl Into<String>) -> Entry {
    Entry { key: key.into(), value: value.into(), line: 0 }
}

fn set(entries: &mut [Entry], key: &str, value: String) {
    if let Some(e) = entries.iter_mut().rfind(|e| e.key == key) {
        e.value = value;
    }
}

/// A new item record, held by canister number `holder`.
pub fn new_item(weapons: &[Weapon], item: NewItem, holder: &str, id: String) -> Block {
    let def = if item.kind.has_def() { item.def } else { 0 };
    let shots = if item.kind == ItemKind::Clip { clip_shots(weapons, def) } else { 0 };
    let e = vec![
        entry("type", item.kind.word()),
        entry("raw_0001", "00"),
        entry("holder_index", holder),
        entry("holder_kind", "canister"),
        entry("item_trigger", "255"),
        entry("raw_0006", "0000"),
        entry("ultra_equipment", "1"),
        entry("delay", "0"),
        entry("from_unit", "255"),
        entry("in_weapon", "none"),
        entry("shots_left", shots.to_string()),
        entry("key_trigger", "255"),
        entry("status", "0"),
        entry("weapon_def", def.to_string()),
        entry("raw_0015", "00"),
        entry("clip", "none"),
        entry("combi_weapon", "0"),
        entry("second_clip", "none"),
        entry("second_status", "0"),
        entry("raw_001f", "00"),
    ];
    Block { kind: "item".into(), args: vec![id], line: 0, entries: e, rows: Vec::new() }
}

/// What a click on a free square places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NewCanister {
    #[default]
    Item,
    Box,
    Body(u8),
}

/// A single item's `body_type`, as in the maps (DESIGN §4.4, from the
/// data only): the item's `weapon_def`, or 64 for a door key.
pub fn single_body_type(item: &Block) -> String {
    if item.get("type").is_some_and(|e| e.value.starts_with("door_key")) {
        return "64".into();
    }
    item.get("weapon_def").map(|e| e.value.clone()).unwrap_or_default()
}

/// The canister entries after its items changed: type, picture and,
/// for a single item, `body_type` = the item's `weapon_def`.
fn refreshed(weapons: &[Weapon], entries: &[Entry], items: &[&Block]) -> Result<Vec<Entry>, String> {
    let get = |k: &str| entries.iter().rfind(|e| e.key == k).map(|e| e.value.clone()).unwrap_or_default();
    let kind = get("type");
    let body: u32 = get("body_type").parse().unwrap_or(0);
    let first = items.first().map(|b| picture(weapons, b).ok_or_else(|| format!("{} has no picture", b.id()))).transpose()?;
    let (t, pic) = canister_picture(&kind, body, facing(&get("direction")), items.len(), first)
        .ok_or_else(|| format!("a {kind} canister has no picture rule"))?;
    let mut new = entries.to_vec();
    set(&mut new, "type", t.into());
    set(&mut new, "animation_group", pic.to_string());
    if t == "single_item"
        && let Some(it) = items.first()
    {
        set(&mut new, "body_type", single_body_type(it));
    }
    Ok(new)
}

/// Place a new canister on `pos` (B13): a single item holding `item`,
/// an empty box, or a dead body.
pub fn place(map: &MapState, weapons: &[Weapon], what: NewCanister, item: NewItem, face: u32, pos: [i32; 3]) -> Result<Command, String> {
    for f in ["canisters.txt", "items.txt"] {
        if !map.files.contains_key(f) {
            return Err(format!("the map has no {f}"));
        }
    }
    if map.index(pos[0], pos[1], pos[2]).is_none() {
        return Err(format!("{} {} level {} is off the map", pos[0], pos[1], pos[2]));
    }
    if let Some(c) = canister_at(map, pos) {
        return Err(format!("{} is already on this square", map.files["canisters.txt"].blocks[c].id()));
    }
    let n = next_number(map, "canisters.txt", "c");
    let cid = format!("c{n}");
    let (kind, body) = match what {
        NewCanister::Item => ("single_item", 0),
        NewCanister::Box => ("box", 149),
        NewCanister::Body(b) => ("dead_body", b as u32),
    };
    let face = if what == NewCanister::Item { 0 } else { face % 8 };
    let entries = vec![
        entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
        entry("raw_0003", "00"),
        entry("direction", DIRECTIONS[face as usize]),
        entry("class", "canister"),
        entry("raw_0006", "0000"),
        entry("animation_id", "0"),
        entry("animation_group", "0"),
        entry("raw_000e", "00*38 020000000000000032000000"),
        entry("type", kind),
        entry("body_type", body.to_string()),
        entry("raw_0042", "0000"),
    ];
    let mut changes = Vec::new();
    let mut held = Vec::new();
    if what == NewCanister::Item {
        let iid = format!("i{}", next_number(map, "items.txt", "i"));
        let it = new_item(weapons, item, &n.to_string(), iid.clone());
        held.push(it.clone());
        let at = map.files["items.txt"].blocks.len();
        changes.push(Change::AddBlock { file: "items.txt".into(), at, block: it });
    }
    let refs: Vec<&Block> = held.iter().collect();
    let entries = refreshed(weapons, &entries, &refs)?;
    let block = Block { kind: "canister".into(), args: vec![cid.clone()], line: 0, entries, rows: Vec::new() };
    let at = map.files["canisters.txt"].blocks.len();
    changes.insert(0, Change::AddBlock { file: "canisters.txt".into(), at, block });
    let what = match what {
        NewCanister::Item => format!("{} {}", item.kind.word(), if item.kind.has_def() { item.def.to_string() } else { String::new() }),
        NewCanister::Box => "box".into(),
        NewCanister::Body(b) => format!("dead body {b}"),
    };
    Ok(Command { name: format!("Place {cid} ({}) at {} {} level {}", what.trim(), pos[0], pos[1], pos[2]), changes })
}

/// Add a new item to canister block `at` (B13).
pub fn add_item(map: &MapState, weapons: &[Weapon], at: usize, item: NewItem) -> Result<Command, String> {
    let c = map.files.get("canisters.txt").and_then(|f| f.blocks.get(at)).ok_or("no such canister")?;
    let cid = c.id();
    let n = cid.strip_prefix('c').ok_or("canister id is not c<number>")?;
    let iid = format!("i{}", next_number(map, "items.txt", "i"));
    let it = new_item(weapons, item, n, iid.clone());
    let mut items: Vec<&Block> = contents(map, &cid).into_iter().map(|i| &map.files["items.txt"].blocks[i]).collect();
    items.push(&it);
    let new = refreshed(weapons, &c.entries, &items)?;
    let mut changes = vec![Change::AddBlock { file: "items.txt".into(), at: map.files["items.txt"].blocks.len(), block: it.clone() }];
    if new != c.entries {
        changes.push(Change::Keys { file: "canisters.txt".into(), block: at, old: c.entries.clone(), new });
    }
    Ok(Command { name: format!("Add {iid} ({}) to {cid}", item.kind.word()), changes })
}

/// Remove item block `item` from canister block `at` (B13). Removing
/// the last item of a single item or pile removes the canister too.
pub fn remove_item(map: &MapState, weapons: &[Weapon], at: usize, item: usize) -> Result<Command, String> {
    let c = map.files.get("canisters.txt").and_then(|f| f.blocks.get(at)).ok_or("no such canister")?;
    let cid = c.id();
    let held = contents(map, &cid);
    if !held.contains(&item) {
        return Err(format!("that item is not in {cid}"));
    }
    let iid = map.files["items.txt"].blocks[item].id();
    let rest: Vec<&Block> = held.iter().filter(|&&i| i != item).map(|&i| &map.files["items.txt"].blocks[i]).collect();
    let kind = c.get("type").map(|e| e.value.clone()).unwrap_or_default();
    if rest.is_empty() && (kind == "single_item" || kind == "pile") {
        // The B6 delete of the canister takes its item and their links.
        let (mut cmd, _) = crate::edit::delete_record(map, "canisters.txt", at)?;
        cmd.name = format!("Remove {iid} and the now empty {cid}");
        return Ok(cmd);
    }
    // Links to the item go too (objectives, keys): the B6 delete.
    let (mut cmd, _) = crate::edit::delete_record(map, "items.txt", item)?;
    let new = refreshed(weapons, &c.entries, &rest)?;
    if new != c.entries {
        cmd.changes.insert(0, Change::Keys { file: "canisters.txt".into(), block: at, old: c.entries.clone(), new });
    }
    cmd.name = format!("Remove {iid} from {cid}");
    Ok(cmd)
}

/// Turn canister block `at` by `step` eighths (B13); a single item or
/// pile has no facing.
pub fn turn(map: &MapState, weapons: &[Weapon], at: usize, step: i32) -> Result<Command, String> {
    let c = map.files.get("canisters.txt").and_then(|f| f.blocks.get(at)).ok_or("no such canister")?;
    let kind = c.get("type").map(|e| e.value.clone()).unwrap_or_default();
    if kind != "box" && kind != "dead_body" {
        return Err(format!("a {kind} cannot be turned"));
    }
    let f = (facing(&c.get("direction").map(|e| e.value.clone()).unwrap_or_default()) as i32 + step).rem_euclid(8) as usize;
    let mut new = c.entries.clone();
    set(&mut new, "direction", DIRECTIONS[f].into());
    let items: Vec<&Block> = contents(map, &c.id()).into_iter().map(|i| &map.files["items.txt"].blocks[i]).collect();
    let new = refreshed(weapons, &new, &items)?;
    Ok(Command {
        name: format!("Turn {} to {}", c.id(), DIRECTIONS[f]),
        changes: vec![Change::Keys { file: "canisters.txt".into(), block: at, old: c.entries.clone(), new }],
    })
}

/// Move canister block `at` by `delta` (B13).
pub fn move_canister(map: &MapState, at: usize, delta: [i32; 3]) -> Result<Command, String> {
    let c = map.files.get("canisters.txt").and_then(|f| f.blocks.get(at)).ok_or("no such canister")?;
    let p: Vec<i32> = c.get("pos").ok_or("canister has no pos")?.value.split(' ').filter_map(|v| v.parse().ok()).collect();
    let np = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
    if map.index(np[0], np[1], np[2]).is_none() {
        return Err(format!("{} {} level {} is off the map", np[0], np[1], np[2]));
    }
    if let Some(o) = canister_at(map, np).filter(|&o| o != at) {
        return Err(format!("{} is already on {} {} level {}", map.files["canisters.txt"].blocks[o].id(), np[0], np[1], np[2]));
    }
    let mut new = c.entries.clone();
    set(&mut new, "pos", format!("{} {} {}", np[0], np[1], np[2]));
    let mut changes = vec![Change::Keys { file: "canisters.txt".into(), block: at, old: c.entries.clone(), new }];
    // Objectives about its items go with it (B15).
    for it in contents(map, &c.id()) {
        if let Some(n) = map.files["items.txt"].blocks[it].id().strip_prefix('i').and_then(|n| n.parse().ok()) {
            changes.extend(crate::objectives::follow(map, "item", n, np));
        }
    }
    Ok(Command { name: format!("Move {} to {} {} level {}", c.id(), np[0], np[1], np[2]), changes })
}

/// The block index of canister `id`.
pub fn canister_block(map: &MapState, id: &str) -> Option<usize> {
    find_record(map, "canisters.txt", id)
}
