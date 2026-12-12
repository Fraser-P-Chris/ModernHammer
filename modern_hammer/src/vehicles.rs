//! Vehicles (EDITOR_FEATURES B12): place, turn, move and delete them.
//!
//! A new vehicle is built from its type's template in
//! `rules/vehicles.txt` (VehicDef.dat), as the original editor does, plus
//! what every vehicle in the 15 maps has (DESIGN §4.4 "Vehicles"):
//! - it fills a 3 × 3 × 3 block of squares around and above its `pos`,
//!   listed in one fixed order (the order its picture parts are drawn);
//! - its sight and movement bits are the same: each square is split
//!   into 3 × 3 × 3 small cells, and the vehicle fills the 7 × 7 × 7
//!   small cells around the middle of the square above `pos`;
//! - each weapon and its ammo are items of its own, held by nobody;
//! - a premade reinforcement reactor (on its square in 5 of 6) names
//!   it, and it names the reactor back.

use std::collections::HashMap;
use std::path::Path;

use crate::canisters::{ItemKind, NewItem, Weapon, new_item};
use crate::edit::{Change, Command, find_record};
use crate::map::MapState;
use crate::records::{encode_raw, raw_bytes};
use crate::roster::{next_number, parse_covers};
use crate::text::{self, Block, Entry};

/// A vehicle type's template (one `[vehicle N]` of rules/vehicles.txt).
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleType {
    /// 1–7, as `type` in the maps.
    pub number: u8,
    pub word: &'static str,
    pub group: u32,
    /// BS, WS, S, T, Ld, max AP, AP.
    pub stats: [u8; 7],
    pub kill_experience: u16,
    /// Weapon numbers and their ammo types (-1 = none).
    pub weapons: [i32; 4],
    pub ammo: [i32; 4],
    pub height: u8,
    pub hull: [u8; 4],
    pub tread: [u8; 4],
    pub turret: [u8; 4],
    /// Turret picture group, 0 = no turret.
    pub turret_group: u32,
    pub max_passengers: u32,
    /// Dreadnought legs, body, right arm, left arm.
    pub limbs: [[u8; 4]; 4],
}

impl VehicleType {
    /// Ultramarine vehicles are types 1–4, Chaos 5–7.
    pub fn chaos(&self) -> bool {
        self.number >= 5
    }
}

/// Read the 7 vehicle templates from `rules/vehicles.txt`.
pub fn load_types(rules_dir: &Path) -> Result<Vec<VehicleType>, String> {
    let path = rules_dir.join("vehicles.txt");
    let f = text::read(&path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for b in f.blocks.iter().filter(|b| b.kind == "vehicle") {
        let v = |k: &str| b.get(k).map(|e| e.value.clone()).ok_or_else(|| format!("{}: vehicle {} has no {k}", path.display(), b.id()));
        let nums = |k: &str| -> Result<Vec<i64>, String> {
            v(k)?.split_whitespace().map(|t| t.parse::<i64>().map_err(|_| format!("{}: vehicle {} {k}: {t}", path.display(), b.id()))).collect()
        };
        let four = |k: &str| -> Result<[u8; 4], String> {
            let n = nums(k)?;
            if n.len() != 4 {
                return Err(format!("{}: vehicle {} {k} needs 4 numbers", path.display(), b.id()));
            }
            Ok([n[0] as u8, n[1] as u8, n[2] as u8, n[3] as u8])
        };
        let one = |k: &str| -> Result<i64, String> { Ok(*nums(k)?.first().unwrap_or(&0)) };
        let number = one("type")? as u8;
        let Some(word) = crate::fields::VEHICLE_TYPES.get(number as usize).copied().filter(|_| (1..=7).contains(&number)) else {
            continue;
        };
        let w = nums("weapons")?;
        let a = nums("ammo")?;
        if w.len() != 4 || a.len() != 4 {
            return Err(format!("{}: vehicle {} needs 4 weapons and 4 ammo", path.display(), b.id()));
        }
        out.push(VehicleType {
            number,
            word,
            group: one("animation_group")? as u32,
            stats: [
                one("ballistic_skill")? as u8,
                one("weapon_skill")? as u8,
                one("strength")? as u8,
                one("toughness")? as u8,
                one("leadership")? as u8,
                one("max_action_points")? as u8,
                one("action_points")? as u8,
            ],
            kill_experience: one("kill_experience")? as u16,
            weapons: [w[0] as i32, w[1] as i32, w[2] as i32, w[3] as i32],
            ammo: [a[0] as i32, a[1] as i32, a[2] as i32, a[3] as i32],
            height: one("height")? as u8,
            hull: four("hull_armour")?,
            tread: four("tread_armour")?,
            turret: four("turret_armour")?,
            turret_group: one("turret_animation_group")? as u32,
            max_passengers: one("max_passengers")? as u32,
            limbs: [
                four("dreadnought_leg_armour")?,
                four("dreadnought_body_armour")?,
                four("dreadnought_right_arm_armour")?,
                four("dreadnought_left_arm_armour")?,
            ],
        });
    }
    out.sort_by_key(|t| t.number);
    if out.len() != 7 {
        return Err(format!("{}: expected 7 vehicle types, found {}", path.display(), out.len()));
    }
    Ok(out)
}

/// The 27 squares a vehicle fills, from its `pos`, in the order of every
/// vehicle in the maps: top level, then the middle, then the bottom,
/// then the rest of the middle.
pub const COVER_ORDER: [[i32; 3]; 27] = [
    [-1, -1, 2], [-1, 0, 2], [0, 0, 2], [0, -1, 2], [-1, 1, 2], [0, 1, 2], [1, 1, 2], [1, 0, 2], [1, -1, 2],
    [-1, 1, 1], [0, 1, 1], [1, 1, 1], [1, 0, 1], [1, -1, 1],
    [-1, 1, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0], [1, -1, 0], [-1, -1, 0], [-1, 0, 0], [0, 0, 0], [0, -1, 0],
    [-1, -1, 1], [-1, 0, 1], [0, 0, 1], [0, -1, 1],
];

/// The squares a vehicle on `pos` fills, in `COVER_ORDER`.
pub fn squares(pos: [i32; 3]) -> Vec<[i32; 3]> {
    COVER_ORDER.iter().map(|d| [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]).collect()
}

/// The sight / movement word of the covered square at offset `d` from
/// `pos`: bit `9 z + 3 y + x` is the small cell (x, y, z) of that square.
/// The vehicle fills small cells −2…4 in x and y and 1…7 in z, counted
/// from the start of its own square (7 × 7 × 7 around the middle of the
/// square above it).
pub fn bits(d: [i32; 3]) -> u32 {
    let mut w = 0;
    for z in 0..3 {
        for y in 0..3 {
            for x in 0..3 {
                let (gx, gy, gz) = (d[0] * 3 + x, d[1] * 3 + y, d[2] * 3 + z);
                if (-2..=4).contains(&gx) && (-2..=4).contains(&gy) && (1..=7).contains(&gz) {
                    w |= 1 << (9 * z + 3 * y + x);
                }
            }
        }
    }
    w
}

/// Every square filled by a vehicle, and which one (block index).
pub fn taken(map: &MapState, skip: Option<usize>) -> HashMap<[i32; 3], usize> {
    let mut out = HashMap::new();
    if let Some(f) = map.files.get("vehicles.txt") {
        for (i, b) in f.blocks.iter().enumerate() {
            if Some(i) == skip || b.get("type").is_some_and(|e| e.value == "deleted") {
                continue;
            }
            for s in b.get("covers").map(|e| parse_covers(&e.value)).unwrap_or_default() {
                out.insert(s, i);
            }
        }
    }
    out
}

/// The vehicle (block index) filling `square`, if any.
pub fn vehicle_at(map: &MapState, square: [i32; 3]) -> Option<usize> {
    taken(map, None).get(&square).copied()
}

/// Check that a vehicle can stand on these squares: on the map, no
/// character and no other vehicle there.
fn check_squares(map: &MapState, sq: &[[i32; 3]], skip: Option<usize>) -> Result<(), String> {
    let units = crate::roster::taken(map, None);
    let vehicles = taken(map, skip);
    for s in sq {
        if map.index(s[0], s[1], s[2]).is_none() {
            return Err(format!("{} {} level {} is off the map", s[0], s[1], s[2]));
        }
        if let Some(&u) = units.get(s) {
            return Err(format!("{} stands on {} {} level {}", map.files["units.txt"].blocks[u].id(), s[0], s[1], s[2]));
        }
        if let Some(&v) = vehicles.get(s) {
            return Err(format!("{} is on {} {} level {}", map.files["vehicles.txt"].blocks[v].id(), s[0], s[1], s[2]));
        }
    }
    Ok(())
}

/// Whether a vehicle may stand on `squares` (B11 uses it for characters).
pub fn vehicle_on(map: &MapState, sq: &[[i32; 3]], skip: Option<usize>) -> Option<String> {
    let vehicles = taken(map, skip);
    sq.iter().find_map(|s| vehicles.get(s).map(|&v| map.files["vehicles.txt"].blocks[v].id()))
}

/// The highest animation id any record of the map uses.
fn last_animation_id(map: &MapState) -> i64 {
    let mut best = 0;
    for f in map.files.values() {
        for b in &f.blocks {
            for e in &b.entries {
                if e.key == "animation_id" || e.key == "extra_animation_id" {
                    best = best.max(e.value.parse::<i64>().unwrap_or(0));
                }
            }
        }
        // Turret ids are in the vehicles' raw bytes.
        if f.blocks.first().is_some_and(|b| b.kind == "vehicle") {
            for b in &f.blocks {
                let raw = raw_bytes(b);
                let id = i32::from_le_bytes([0x1d0, 0x1d1, 0x1d2, 0x1d3].map(|o| raw.get(&o).copied().unwrap_or(0)));
                best = best.max(id as i64);
            }
        }
    }
    best
}

fn entry(key: &str, value: impl Into<String>) -> Entry {
    Entry { key: key.into(), value: value.into(), line: 0 }
}

/// Passengers a new vehicle has room for (see `vehicle_block`).
pub const MAX_PASSENGERS: u32 = 10;

const DIRECTIONS: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];

/// Item numbers for a new vehicle's weapons and ammo: (weapon slot items,
/// ammo slot items), each `None` for an empty slot. Weapons first, then
/// clips, as in the maps.
fn item_numbers(t: &VehicleType, first: u32) -> ([Option<u32>; 4], [Option<u32>; 4]) {
    let mut n = first;
    let mut w = [None; 4];
    let mut a = [None; 4];
    for k in 0..4 {
        if t.weapons[k] >= 0 {
            w[k] = Some(n);
            n += 1;
        }
    }
    for k in 0..4 {
        if t.weapons[k] >= 0 && t.ammo[k] >= 0 {
            a[k] = Some(n);
            n += 1;
        }
    }
    (w, a)
}

/// The record of a new vehicle (DESIGN §4.4).
#[allow(clippy::too_many_arguments)] // the parts of one record
pub fn vehicle_block(
    t: &VehicleType,
    pos: [i32; 3],
    face: usize,
    id: String,
    anim: i64,
    reactor: u16,
    weapons: [Option<u32>; 4],
    ammo: [Option<u32>; 4],
) -> Block {
    let s = t.stats;
    // 0x62: reactor, 4 weapon items, 4 ammo items, 6 zero bytes, height, 0.
    let mut b62: Vec<u8> = reactor.to_le_bytes().to_vec();
    for slot in weapons.iter().chain(ammo.iter()) {
        b62.extend(slot.map_or(0xffff, |n| n as u16).to_le_bytes());
    }
    b62.extend([0; 6]);
    b62.extend([t.height, 0]);
    // 0xE8 … 0x537.
    let mut tail: Vec<u8> = Vec::new();
    for _ in 0..2 {
        for d in COVER_ORDER {
            tail.extend(bits(d).to_le_bytes());
        }
    }
    tail.extend([0, 0]);
    tail.extend(t.hull);
    tail.extend(t.tread);
    tail.extend(t.turret);
    let turret = t.turret_group != 0;
    // Turret facing: the vehicle's (5 of 5); 4 without a turret (5 of 5).
    tail.extend([if turret { face as u8 } else { 4 }, 0]);
    tail.extend((if turret { anim as i32 + 1 } else { -1 }).to_le_bytes());
    tail.extend(t.turret_group.to_le_bytes());
    tail.extend([0xff; 10]); // no passengers
    tail.extend([0, 0]);
    // Room for 10 passengers in 8 of the 10 vehicles in the maps, whatever
    // the template says (the 2 in map 11 have 0).
    tail.extend(MAX_PASSENGERS.to_le_bytes());
    tail.extend([0; 4]);
    for limb in t.limbs {
        tail.extend(limb);
    }
    tail.resize(0x51e - 0xe8, 0);
    // 0x51E: 1 in all Ultramarine vehicles, 5 in 3 of 5 Chaos ones
    // (meaning **unverified**); 0x522: 100 three times (8 of 10).
    tail.extend([if t.chaos() { 5 } else { 1 }, 0, 0, 0, 100, 100, 100]);
    tail.extend([0xff; 16]); // no spells on it
    tail.extend([0; 3]);
    debug_assert_eq!(tail.len(), 0x538 - 0xe8);
    let covers: Vec<String> = squares(pos).iter().map(|q| format!("{},{},{}", q[0], q[1], q[2])).collect();
    let e = vec![
        entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
        entry("raw_0003", "00"),
        entry("direction", DIRECTIONS[face % 8]),
        entry("class", "vehicle"),
        entry("raw_0006", "0000"),
        entry("animation_id", anim.to_string()),
        entry("animation_group", t.group.to_string()),
        entry("raw_000e", "00*38 020000000000000032000000"),
        entry("type", t.word),
        entry("ballistic_skill", s[0].to_string()),
        entry("weapon_skill", s[1].to_string()),
        entry("strength", s[2].to_string()),
        entry("toughness", s[3].to_string()),
        entry("leadership", s[4].to_string()),
        entry("max_action_points", s[5].to_string()),
        entry("raw_0047", "000000"),
        entry("action_points", s[6].to_string()),
        // Out of control 0, three 1.0 floats, alive 1 (10 of 10).
        entry("raw_004c", "000000000000803f0000803f0000803f01000000"),
        entry("kill_experience", t.kill_experience.to_string()),
        entry("raw_0062", encode_raw(&b62)),
        entry("covers", covers.join(" ")),
        entry("raw_00e8", encode_raw(&tail)),
    ];
    Block { kind: "vehicle".into(), args: vec![id], line: 0, entries: e, rows: Vec::new() }
}

fn holderless(mut b: Block, clip: Option<String>) -> Block {
    for e in b.entries.iter_mut() {
        match e.key.as_str() {
            "holder_kind" => e.value = "unit".into(),
            "clip" => {
                if let Some(c) = &clip {
                    e.value = c.clone();
                }
            }
            _ => {}
        }
    }
    b
}

/// Place a new vehicle of type `t` facing `face` (0 = N … 7 = NW) on
/// `pos` (its bottom middle square), with its weapons, ammo and premade
/// reinforcement reactor (B12).
pub fn place(map: &MapState, types: &[VehicleType], weapons: &[Weapon], number: u8, face: usize, pos: [i32; 3]) -> Result<Command, String> {
    let t = types.iter().find(|t| t.number == number).ok_or_else(|| format!("no vehicle type {number}"))?;
    let vf = map.files.get("vehicles.txt").ok_or("the map has no vehicles.txt")?;
    let rf = map.files.get("reactors.txt").ok_or("the map has no reactors.txt")?;
    let itf = map.files.get("items.txt").ok_or("the map has no items.txt")?;
    check_squares(map, &squares(pos), None).map_err(|e| format!("a {} cannot stand here: {e}", t.word))?;
    let vn = next_number(map, "vehicles.txt", "v");
    let rn = next_number(map, "reactors.txt", "r");
    if vn > 254 {
        return Err("a reactor can only bring vehicles v0–v254".into());
    }
    if rn > 0xffff {
        return Err("too many reactors".into());
    }
    let first = next_number(map, "items.txt", "i");
    let (wi, ai) = item_numbers(t, first);
    let anim = last_animation_id(map) + 1;
    let vid = format!("v{vn}");
    let mut changes = vec![Change::AddBlock {
        file: "vehicles.txt".into(),
        at: vf.blocks.len(),
        block: vehicle_block(t, pos, face % 8, vid.clone(), anim, rn as u16, wi, ai),
    }];
    let mut items = Vec::new();
    for k in 0..4 {
        if let Some(n) = wi[k] {
            let clip = ai[k].map(|c| format!("i{c}"));
            let b = new_item(weapons, NewItem { kind: ItemKind::Weapon, def: t.weapons[k] as u8 }, "65535", format!("i{n}"));
            items.push((n, holderless(b, clip)));
        }
    }
    for k in 0..4 {
        if let Some(n) = ai[k] {
            let b = new_item(weapons, NewItem { kind: ItemKind::Clip, def: t.ammo[k] as u8 }, "65535", format!("i{n}"));
            items.push((n, holderless(b, None)));
        }
    }
    items.sort_by_key(|(n, _)| *n);
    for (k, (_, b)) in items.into_iter().enumerate() {
        changes.push(Change::AddBlock { file: "items.txt".into(), at: itf.blocks.len() + k, block: b });
    }
    let mut reactor = crate::links::new_reactor("door_lock", pos, format!("r{rn}"), None)?;
    for e in reactor.entries.iter_mut() {
        match e.key.as_str() {
            "type" => e.value = "premade_reinforcement".into(),
            "premade_squad" => e.value = "255".into(),
            "premade_vehicle" => e.value = vn.to_string(),
            _ => {}
        }
    }
    changes.push(Change::AddBlock { file: "reactors.txt".into(), at: rf.blocks.len(), block: reactor });
    Ok(Command {
        name: format!("Place {vid} ({}) at {} {} level {}", t.word, pos[0], pos[1], pos[2]),
        changes,
    })
}

/// The vehicle's position.
fn pos_of(b: &Block) -> Result<[i32; 3], String> {
    let p: Vec<i32> = b.get("pos").ok_or("vehicle has no pos")?.value.split(' ').filter_map(|v| v.parse().ok()).collect();
    if p.len() != 3 {
        return Err("vehicle pos is not x y level".into());
    }
    Ok([p[0], p[1], p[2]])
}

/// Move vehicle block `at` by `delta`, with its reactor (B12).
pub fn move_vehicle(map: &MapState, at: usize, delta: [i32; 3]) -> Result<Command, String> {
    let b = map.files.get("vehicles.txt").and_then(|f| f.blocks.get(at)).ok_or("no such vehicle")?;
    let p = pos_of(b)?;
    let np = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
    let moved: Vec<[i32; 3]> = b.get("covers").map(|e| parse_covers(&e.value)).unwrap_or_default().iter().map(|s| [s[0] + delta[0], s[1] + delta[1], s[2] + delta[2]]).collect();
    check_squares(map, &moved, Some(at)).map_err(|e| format!("{} cannot move: {e}", b.id()))?;
    let mut new = b.entries.clone();
    for e in new.iter_mut() {
        match e.key.as_str() {
            "pos" => e.value = format!("{} {} {}", np[0], np[1], np[2]),
            "covers" => {
                let mut k = 0;
                e.value = e
                    .value
                    .split(' ')
                    .map(|t| {
                        if t == "-" {
                            "-".to_string()
                        } else {
                            let s = moved[k];
                            k += 1;
                            format!("{},{},{}", s[0], s[1], s[2])
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            _ => {}
        }
    }
    let mut changes = vec![Change::Keys { file: "vehicles.txt".into(), block: at, old: b.entries.clone(), new }];
    // Its reactor stands on its square (5 of 6): then it goes along.
    let old_pos = format!("{} {} {}", p[0], p[1], p[2]);
    if let Some(r) = reactor_of(map, &b.id())
        && let Some(rb) = map.files["reactors.txt"].blocks.get(r)
        && rb.get("pos").is_some_and(|e| e.value == old_pos)
    {
        let mut new = rb.entries.clone();
        if let Some(e) = new.iter_mut().rfind(|e| e.key == "pos") {
            e.value = format!("{} {} {}", np[0], np[1], np[2]);
        }
        changes.push(Change::Keys { file: "reactors.txt".into(), block: r, old: rb.entries.clone(), new });
    }
    Ok(Command { name: format!("Move {} to {} {} level {}", b.id(), np[0], np[1], np[2]), changes })
}

/// Turn vehicle block `at` by `step` eighths (+1 = clockwise); its turret
/// turns with it (B12).
pub fn turn(map: &MapState, at: usize, step: i32) -> Result<Command, String> {
    let b = map.files.get("vehicles.txt").and_then(|f| f.blocks.get(at)).ok_or("no such vehicle")?;
    let d = b.get("direction").and_then(|e| DIRECTIONS.iter().position(|w| *w == e.value)).ok_or("vehicle has no direction")?;
    let nd = (d as i32 + step).rem_euclid(8) as usize;
    let mut new = b.entries.clone();
    if let Some(e) = new.iter_mut().rfind(|e| e.key == "direction") {
        e.value = DIRECTIONS[nd].into();
    }
    let raw = raw_bytes(b);
    let has_turret = [0x1d4, 0x1d5, 0x1d6, 0x1d7].iter().any(|o| raw.get(o).copied().unwrap_or(0) != 0);
    if has_turret {
        let t = raw.get(&0x1ce).copied().unwrap_or(0) as i32;
        crate::records::set_raw(&mut new, 0x1ce, &[(t + step).rem_euclid(8) as u8])?;
    }
    Ok(Command {
        name: format!("Turn {} to {}", b.id(), DIRECTIONS[nd]),
        changes: vec![Change::Keys { file: "vehicles.txt".into(), block: at, old: b.entries.clone(), new }],
    })
}

/// The premade reinforcement reactor (block index) that brings vehicle
/// `id`: the one whose `premade_vehicle` is its number.
pub fn reactor_of(map: &MapState, id: &str) -> Option<usize> {
    let n = id.strip_prefix('v')?;
    map.files.get("reactors.txt")?.blocks.iter().position(|r| {
        r.get("type").is_some_and(|e| e.value == "premade_reinforcement") && r.get("premade_vehicle").is_some_and(|e| e.value == n)
    })
}

/// The item ids in a vehicle's weapon and ammo slots: (weapons, ammo).
pub fn slots(b: &Block) -> ([Option<String>; 4], [Option<String>; 4]) {
    let raw = raw_bytes(b);
    let at = |o: usize| {
        let n = u16::from_le_bytes([raw.get(&o).copied().unwrap_or(0xff), raw.get(&(o + 1)).copied().unwrap_or(0xff)]);
        (n != 0xffff).then(|| format!("i{n}"))
    };
    ([at(0x64), at(0x66), at(0x68), at(0x6a)], [at(0x6c), at(0x6e), at(0x70), at(0x72)])
}

/// The vehicle's reactor number (file 0x62).
pub fn reactor_number(b: &Block) -> u16 {
    let raw = raw_bytes(b);
    u16::from_le_bytes([raw.get(&0x62).copied().unwrap_or(0), raw.get(&0x63).copied().unwrap_or(0)])
}

/// The block index of vehicle `id`.
pub fn vehicle_block_of(map: &MapState, id: &str) -> Option<usize> {
    find_record(map, "vehicles.txt", id)
}
