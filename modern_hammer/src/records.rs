//! Mission records shown on the map (EDITOR_FEATURES B5): units,
//! vehicles, canisters, map effects, reactors, triggers, objectives and
//! start squares, read from the map's text files. Read only for now; the
//! files themselves stay in `MapState::files` and are saved unchanged.
//!
//! Which animation frame a record shows follows the game's lookup keys
//! A/W/D/M (DESIGN.md §4.9).

use std::collections::HashMap;

use crate::anim::{AnimGroup, action};
use crate::map::MapState;
use crate::text::{Block, LoadError, numbers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Unit,
    Vehicle,
    Canister,
    Effect,
    Reactor,
    Trigger,
    Objective,
    Start,
}

impl Kind {
    /// File and block kind, in the order they are read.
    pub const ALL: [(Kind, &'static str, &'static str); 8] = [
        (Kind::Unit, "units.txt", "unit"),
        (Kind::Vehicle, "vehicles.txt", "vehicle"),
        (Kind::Canister, "canisters.txt", "canister"),
        (Kind::Effect, "animations.txt", "animation"),
        (Kind::Reactor, "reactors.txt", "reactor"),
        (Kind::Trigger, "triggers.txt", "trigger"),
        (Kind::Objective, "objectives.txt", "objective"),
        (Kind::Start, "starts.txt", "start"),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Unit => "unit",
            Kind::Vehicle => "vehicle",
            Kind::Canister => "canister",
            Kind::Effect => "map effect",
            Kind::Reactor => "reactor",
            Kind::Trigger => "trigger",
            Kind::Objective => "objective",
            Kind::Start => "start",
        }
    }

    /// The `token.obj` frame the game shows for this kind of mission
    /// marker (FUN_00457360, from cell flag bits; DESIGN §4.9): reactor
    /// light bulb, trigger switch box, objective target, start traffic
    /// light. `None` for kinds drawn with their own picture.
    pub fn token(self) -> Option<usize> {
        match self {
            Kind::Reactor => Some(2),
            Kind::Trigger => Some(4),
            Kind::Objective => Some(1),
            Kind::Start => Some(3),
            _ => None,
        }
    }

    /// Order of the tokens on one square, as the game draws them: start,
    /// objective, reactor, trigger, then everything else (characters and
    /// vehicles come after the tokens).
    fn draw_rank(self) -> u8 {
        match self {
            Kind::Start => 0,
            Kind::Objective => 1,
            Kind::Reactor => 2,
            Kind::Trigger => 3,
            _ => 4,
        }
    }
}

/// What frame a picture part wants (DESIGN.md §4.9, from code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// A character: stand, facing D, weapons W and M.
    Character { d: i32, w: i32, m: i32 },
    /// The first frame of the sequence with exactly these keys A/W/D/M:
    /// vehicle parts (walk), turret parts and map effects (anim).
    Keys([i32; 4]),
    /// A destroyed vehicle's part: the death sequence with these keys,
    /// one frame before its end (which frame exactly is **unverified**).
    Wreck([i32; 4]),
    /// This frame of a sprite bank: `Obj\can.obj` (group `CAN_BANK`) for
    /// a canister, `Obj\token.obj` (`TOKEN_BANK`) for a mission marker.
    Bank(usize),
}

/// One picture of a record, drawn on its own square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// Animation group, or `CAN_BANK` / `TOKEN_BANK`.
    pub group: u32,
    pub want: Want,
    /// The square it is drawn on and sorted with.
    pub cell: [i32; 3],
}

/// Keys used for the shared sprite banks in the group table (animation
/// groups are 0–511): the canister bank `data/shared/can.txt` and the
/// mission-marker bank `data/shared/token.txt`.
pub const CAN_BANK: u32 = 1000;
pub const TOKEN_BANK: u32 = 1001;

#[derive(Debug, Clone)]
pub struct Record {
    pub kind: Kind,
    pub id: String,
    pub pos: [i32; 3],
    /// Short text: a unit's name and type, a canister's type, ...
    pub label: String,
    /// Which file and which block in it (`MapState::files`).
    pub file: &'static str,
    pub block: usize,
    /// Its picture parts (empty only if nothing can be drawn).
    pub parts: Vec<Part>,
}

/// One-weapon character types: M is always 0 (DESIGN §4.9, from code:
/// types 1, 3, 10, 23).
const ONE_WEAPON: [&str; 4] = ["tactical_marine", "devastator_marine", "chaos_space_marine", "chaos_cultist"];

/// Master-crafted and named weapons count as their plain weapon
/// (FUN_0044f1a0; DESIGN §4.9).
pub fn plain_weapon(w: i32) -> i32 {
    match w {
        42 => 5,
        43 => 6,
        44 => 8,
        45 => 0,
        46 => 1,
        47 => 2,
        48 => 21,
        49 => 24,
        50 | 52 => 25,
        51 | 53 => 26,
        55 => 54,
        _ => w,
    }
}

/// The W and M keys for a character (DESIGN §4.9, from code). `first` and
/// `second` are the weapon numbers (`weapon_def`) in its two hands.
pub fn weapon_keys(unit_type: &str, first: Option<i32>, second: Option<i32>) -> (i32, i32) {
    let first = first.map(plain_weapon);
    let second = second.map(plain_weapon);
    let mut w = first.map_or(0, |f| f + 1);
    if let Some(s) = second.filter(|s| [23, 29, 41].contains(s)) {
        w = s + 1;
    }
    let m = match (first, second) {
        (Some(_), Some(s)) if !ONE_WEAPON.contains(&unit_type) => s + 13,
        _ => 0,
    };
    if unit_type == "flamer_of_tzeentch" {
        w = 0;
    }
    (w, m)
}

/// `direction` (n, ne, … nw) or `facing` (0–7) as the D key (1–8).
pub fn d_key(b: &Block) -> i32 {
    const DIRS: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];
    if let Some(e) = b.get("facing") {
        return e.value.trim().parse::<i32>().map_or(1, |f| f.rem_euclid(8) + 1);
    }
    b.get("direction").and_then(|e| DIRS.iter().position(|d| *d == e.value.trim())).map_or(1, |i| i as i32 + 1)
}

/// The record's bytes kept in its `raw_XXXX` keys, by file offset
/// (`00*38` = 38 bytes of 00; MAP_FORMAT §8).
pub fn raw_bytes(b: &Block) -> HashMap<usize, u8> {
    let mut out = HashMap::new();
    for e in b.entries.iter() {
        let Some(start) = e.key.strip_prefix("raw_").and_then(|h| usize::from_str_radix(h, 16).ok()) else {
            continue;
        };
        let mut at = start;
        for t in e.value.split_whitespace() {
            let (hex, n) = match t.split_once('*') {
                Some((h, n)) => (h, n.parse().unwrap_or(0)),
                None => (t, 1),
            };
            let bytes: Vec<u8> =
                (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect();
            for _ in 0..n {
                for &x in &bytes {
                    out.insert(at, x);
                    at += 1;
                }
            }
        }
    }
    out
}

/// The bytes of one `raw_XXXX` value, in order (`00*38` = 38 bytes of 00).
pub fn decode_raw(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for t in value.split_whitespace() {
        let (hex, n) = match t.split_once('*') {
            Some((h, n)) => (h, n.parse().unwrap_or(0)),
            None => (t, 1),
        };
        let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        for _ in 0..n {
            out.extend_from_slice(&bytes);
        }
    }
    out
}

/// Write bytes as a `raw_XXXX` value, as the converter does: runs of 8 or
/// more equal bytes as `xx*n`, the bytes between them as one hex word.
pub fn encode_raw(bytes: &[u8]) -> String {
    let mut words = Vec::new();
    let mut hex = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let run = bytes[i..].iter().take_while(|&&b| b == bytes[i]).count();
        if run >= 8 {
            if !hex.is_empty() {
                words.push(std::mem::take(&mut hex));
            }
            words.push(format!("{:02x}*{run}", bytes[i]));
            i += run;
        } else {
            hex.push_str(&format!("{:02x}", bytes[i]));
            i += 1;
        }
    }
    if !hex.is_empty() {
        words.push(hex);
    }
    words.join(" ")
}

/// Put `bytes` at file offset `at` of a record whose bytes there are kept
/// in a `raw_XXXX` key. The value is rewritten only if a byte changes.
/// Fails if no raw key holds all of them.
pub fn set_raw(entries: &mut [crate::text::Entry], at: usize, bytes: &[u8]) -> Result<(), String> {
    for e in entries.iter_mut() {
        let Some(start) = e.key.strip_prefix("raw_").and_then(|h| usize::from_str_radix(h, 16).ok()) else { continue };
        let mut v = decode_raw(&e.value);
        if at < start || at + bytes.len() > start + v.len() {
            continue;
        }
        if v[at - start..at - start + bytes.len()] == *bytes {
            return Ok(());
        }
        v[at - start..at - start + bytes.len()].copy_from_slice(bytes);
        e.value = encode_raw(&v);
        return Ok(());
    }
    Err(format!("no raw key holds bytes {at:#x}–{:#x}", at + bytes.len()))
}

/// A vehicle's picture parts (WH40K.exe FUN_004abe40; DESIGN §4.9, from
/// code). A vehicle is drawn in 9, 14 or 19 parts (height 1, 2, 3; file
/// 0x7A), part k from group `animation_group` + k on the k-th covered
/// square (`covers`), keys walk/0/D/0 (D = direction + 1), first frame.
/// A destroyed vehicle (file 0x5C = 0) shows death/0/D/0 instead. A turret
/// (group at file 0x1D4, 0 = none) adds the same number of parts from its
/// own groups, keys anim/0/turret direction (file 0x1CE) + 1/0.
pub fn vehicle_parts(b: &Block, group: u32, d: i32) -> Vec<Part> {
    let raw = raw_bytes(b);
    let byte = |o: usize| raw.get(&o).copied().unwrap_or(0);
    let n = match byte(0x7A) {
        1 => 9,
        2 => 14,
        3 => 19,
        _ => 0,
    };
    let cells: Vec<Option<[i32; 3]>> = b
        .get("covers")
        .map(|e| {
            e.value
                .split_whitespace()
                .map(|t| {
                    let v: Vec<i32> = t.split(',').filter_map(|x| x.parse().ok()).collect();
                    (v.len() == 3).then(|| [v[0], v[1], v[2]])
                })
                .collect()
        })
        .unwrap_or_default();
    let alive = (0x5C..0x60).any(|o| byte(o) != 0);
    let turret = u32::from_le_bytes([byte(0x1D4), byte(0x1D5), byte(0x1D6), byte(0x1D7)]);
    let turret_d = byte(0x1CE) as i32 + 1;
    let mut out = Vec::new();
    for (k, cell) in cells.iter().take(n).enumerate() {
        let Some(cell) = *cell else { continue };
        let k = k as u32;
        let want = if alive { Want::Keys([action::WALK, 0, d, 0]) } else { Want::Wreck([action::DEATH, 0, d, 0]) };
        out.push(Part { group: group + k, want, cell });
        if turret != 0 {
            out.push(Part { group: turret + k, want: Want::Keys([action::ANIM, 0, turret_d, 0]), cell });
        }
    }
    out
}

/// Every record of the map that is not `deleted`, in file order.
pub fn read(map: &MapState) -> Result<Vec<Record>, LoadError> {
    // Item id -> weapon number, for the units' weapons.
    let mut weapon_of: HashMap<String, i32> = HashMap::new();
    if let Some(f) = map.files.get("items.txt") {
        for b in f.blocks.iter().filter(|b| b.kind == "item") {
            if let Some(w) = b.get("weapon_def").and_then(|e| e.value.parse().ok()) {
                weapon_of.insert(b.id(), w);
            }
        }
    }
    let item = |b: &Block, key: &str| b.get(key).and_then(|e| weapon_of.get(e.value.trim()).copied());

    let mut out = Vec::new();
    for (kind, file, block_kind) in Kind::ALL {
        let Some(f) = map.files.get(file) else { continue };
        let p = &f.path;
        for (bi, b) in f.blocks.iter().enumerate().filter(|(_, b)| b.kind == block_kind) {
            let typ = b.get("type").map(|e| e.value.trim().to_string()).unwrap_or_default();
            if typ == "deleted" {
                continue;
            }
            let pos: Vec<i32> = numbers(b.need("pos", p)?, 3, p)?;
            let pos = [pos[0], pos[1], pos[2]];
            let group = b.get("animation_group").and_then(|e| e.value.parse::<u32>().ok());
            let d = d_key(b);
            let one = |group: u32, want: Want| vec![Part { group, want, cell: pos }];
            let parts = match (kind, group) {
                (Kind::Unit, Some(g)) if g > 0 => {
                    let (w, m) = weapon_keys(&typ, item(b, "ranged_weapon"), item(b, "melee_weapon"));
                    one(g, Want::Character { d, w, m })
                }
                (Kind::Vehicle, Some(g)) if g > 0 => vehicle_parts(b, g, d),
                // FUN_0043dab0: the "group" is a frame of Obj\can.obj.
                (Kind::Canister, Some(g)) => one(CAN_BANK, Want::Bank(g as usize)),
                // FUN_00436890: anim/0/1/0, frame 0.
                (Kind::Effect, Some(g)) if g > 0 => one(g, Want::Keys([action::ANIM, 0, 1, 0])),
                _ => kind.token().map_or_else(Vec::new, |t| one(TOKEN_BANK, Want::Bank(t))),
            };
            let label = match kind {
                Kind::Unit => format!("{} ({typ})", b.get("name").map_or("", |e| e.value.as_str())),
                _ => typ.clone(),
            };
            out.push(Record {
                kind,
                id: b.id(),
                pos,
                label,
                file,
                block: bi,
                parts,
            });
        }
    }
    Ok(out)
}

/// Whether a frame is a real picture rather than a 1 x 1 placeholder.
pub fn is_real(g: &AnimGroup, n: usize) -> bool {
    let r = g.frames[n].rect;
    r[2] > 1 || r[3] > 1
}

/// The frame (index into `g.frames`) a part shows, or `None` if the game's
/// rule finds none (no such sequence or bank frame). The frame may be a
/// 1 x 1 placeholder: most vehicle parts are empty for a given facing.
///
/// Characters: the stand frame with their own weapons and facing (DESIGN
/// §4.9, from code); a few groups have no `stand`, so the editor falls back
/// to other ready actions, then to any frame with the right facing (an
/// editor choice, not the game's).
pub fn choose_frame(g: &AnimGroup, want: Want) -> Option<usize> {
    let seqs = &g.sequences;
    let real = |n: usize| is_real(g, n);
    match want {
        Want::Character { d, w, m } => {
            let fallback = [action::STAND, action::C_READY, action::S_READY, action::WALK, action::ANIM];
            let exact = fallback.iter().find_map(|&a| seqs.iter().find(|s| s.keys == [a, w, d, m]));
            match exact {
                Some(s) if real(s.first) => Some(s.first),
                _ => {
                    let in_order = fallback
                        .iter()
                        .flat_map(|&a| seqs.iter().filter(move |s| s.action() == a && s.facing() == d))
                        .flat_map(|s| s.first..=s.last);
                    let facing_any = seqs.iter().filter(|s| s.facing() == d).flat_map(|s| s.first..=s.last);
                    in_order.chain(facing_any).chain(0..g.frames.len()).find(|&n| real(n))
                }
            }
        }
        Want::Keys(k) => seqs.iter().find(|s| s.keys == k).map(|s| s.first),
        Want::Wreck(k) => seqs.iter().find(|s| s.keys == k).map(|s| s.last.saturating_sub(1).max(s.first)),
        Want::Bank(n) => (n < g.frames.len()).then_some(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Frame, Sequence};
    use crate::text;
    use std::path::Path;

    fn group(seqs: &[([i32; 4], usize, usize)]) -> AnimGroup {
        let n = seqs.iter().map(|s| s.2 + 1).max().unwrap_or(0);
        AnimGroup {
            id: 1,
            image: "x.png".into(),
            transparent: 255,
            sequences: seqs.iter().map(|&(keys, first, last)| Sequence { keys, first, last }).collect(),
            frames: vec![Frame { rect: [0, 0, 2, 2], offset: [0, 0] }; n],
        }
    }

    #[test]
    fn weapons_become_w_and_m() {
        // Terminator: Assault Cannon (16) + Terminator Power Fist (31).
        assert_eq!(weapon_keys("terminator", Some(16), Some(31)), (17, 44));
        // Tactical marine: one weapon only, M = 0.
        assert_eq!(weapon_keys("tactical_marine", Some(5), Some(22)), (6, 0));
        // Master-crafted bolter (42) counts as a bolter (5).
        assert_eq!(weapon_keys("captain", Some(42), None), (6, 0));
        // Lightning claws in the second hand set W too.
        assert_eq!(weapon_keys("assault_marine", Some(0), Some(23)), (24, 36));
        // Empty hands.
        assert_eq!(weapon_keys("librarian", None, None), (0, 0));
        assert_eq!(weapon_keys("flamer_of_tzeentch", Some(70), None), (0, 0));
    }

    #[test]
    fn facing_and_direction_give_d() {
        let f = text::parse(
            Path::new("t.txt"),
            "[unit u0]\nfacing = 4\n\n[canister c0]\ndirection = nw\n\n[start s]\n".to_string(),
        )
        .unwrap();
        assert_eq!(d_key(&f.blocks[0]), 5);
        assert_eq!(d_key(&f.blocks[1]), 8);
        assert_eq!(d_key(&f.blocks[2]), 1);
    }

    #[test]
    fn frame_choice_and_fallbacks() {
        let g = group(&[
            ([2, 6, 3, 0], 0, 3),        // walk, bolter, facing 3
            ([16, 6, 3, 0], 4, 5),       // stand, bolter, facing 3
            ([16, 1, 3, 0], 6, 7),       // stand, bolt pistol, facing 3
            ([2, 6, 5, 0], 8, 9),        // walk, facing 5
            ([34, 0, 5, 0], 10, 12),     // death, facing 5
            ([1, 0, 2, 0], 13, 13),      // anim, facing 2
        ]);
        let ch = |d, w, m| choose_frame(&g, Want::Character { d, w, m });
        assert_eq!(ch(3, 1, 0), Some(6)); // exact stand
        assert_eq!(ch(3, 9, 0), Some(4)); // stand, other weapon
        assert_eq!(ch(5, 6, 0), Some(8)); // no stand: walk
        assert_eq!(ch(3, 6, 0), Some(4)); // stand before walk with the same weapons
        assert_eq!(ch(7, 6, 0), Some(0)); // nothing for facing 7: first sequence
        // Exact keys only, first frame; the wreck one frame before the end.
        assert_eq!(choose_frame(&g, Want::Keys([1, 0, 2, 0])), Some(13));
        assert_eq!(choose_frame(&g, Want::Keys([1, 0, 3, 0])), None);
        assert_eq!(choose_frame(&g, Want::Wreck([34, 0, 5, 0])), Some(11));
        assert_eq!(choose_frame(&g, Want::Bank(13)), Some(13));
        assert_eq!(choose_frame(&g, Want::Bank(14)), None);
    }

    #[test]
    fn character_placeholders_are_skipped() {
        let mut g = group(&[([16, 6, 3, 0], 0, 1), ([2, 6, 3, 0], 2, 3), ([1, 0, 4, 0], 4, 4)]);
        for n in [0, 1, 2, 4] {
            g.frames[n].rect = [0, 0, 1, 1];
        }
        let ch = |d| choose_frame(&g, Want::Character { d, w: 6, m: 0 });
        // `stand` for facing 3 is all placeholders: the next real frame with facing 3.
        assert_eq!(ch(3), Some(3));
        // Nothing real for facing 4: the first real frame anywhere.
        assert_eq!(ch(4), Some(3));
        // Other wants return the game's frame even if it is a placeholder.
        assert_eq!(choose_frame(&g, Want::Keys([1, 0, 4, 0])), Some(4));
        assert!(!is_real(&g, 4));
    }

    #[test]
    fn raw_bytes_expand_runs() {
        let f = text::parse(Path::new("t.txt"), "[vehicle v0]\nraw_0003 = 00\nraw_000e = ab*3 0102\n".to_string()).unwrap();
        let r = raw_bytes(&f.blocks[0]);
        assert_eq!(r[&3], 0);
        assert_eq!((r[&0xe], r[&0x10], r[&0x11], r[&0x12]), (0xab, 0xab, 1, 2));
        assert_eq!(r.len(), 6);
    }

    #[test]
    fn raw_values_write_back_as_read() {
        for v in ["00*38 020000000000000032000000", "ff30 00*512", "3130 00*255 6520", "00*514", "000000", "ab"] {
            assert_eq!(encode_raw(&decode_raw(v)), v);
        }
        let f = text::parse(Path::new("t.txt"), "[o o0]\nraw_005e = ff30 00*512\n".to_string()).unwrap();
        let mut e = f.blocks[0].entries.clone();
        set_raw(&mut e, 0x5e, &[0x23]).unwrap();
        assert_eq!(e[0].value, "2330 00*512");
        assert!(set_raw(&mut e, 0x5e + 514, &[1]).is_err());
    }

    #[test]
    fn vehicles_are_drawn_in_parts() {
        // Height 1 (9 parts) at file 0x7A, alive (0x5C), turret group 65 at
        // 0x1D4 facing 2 (0x1CE = 1); 9 covered squares, one of them empty.
        let mut src = String::from("[vehicle v0]\ndirection = se\n");
        src += "raw_005c = 01000000\nraw_007a = 01\nraw_01ce = 01 00*5 41000000\n";
        src += "covers = 1,1,0 2,1,0 3,1,0 1,2,0 - 3,2,0 1,3,0 2,3,0 3,3,0 9,9,9\n";
        let f = text::parse(Path::new("t.txt"), src.clone()).unwrap();
        let b = &f.blocks[0];
        let parts = vehicle_parts(b, 46, d_key(b));
        assert_eq!(parts.len(), 16); // 8 squares x (hull + turret)
        assert_eq!(parts[0], Part { group: 46, want: Want::Keys([2, 0, 4, 0]), cell: [1, 1, 0] });
        assert_eq!(parts[1], Part { group: 65, want: Want::Keys([1, 0, 2, 0]), cell: [1, 1, 0] });
        // The empty square (part 4) is skipped, but the numbering goes on.
        assert_eq!(parts[8].group, 46 + 5);
        assert_eq!(parts[15].cell, [3, 3, 0]);
        // Destroyed: the death sequence.
        let f = text::parse(Path::new("t.txt"), src.replace("raw_005c = 01000000", "raw_005c = 00000000")).unwrap();
        let parts = vehicle_parts(&f.blocks[0], 46, 4);
        assert_eq!(parts[0].want, Want::Wreck([34, 0, 4, 0]));
    }
}

/// One picture of a record (one part), ready to draw.
#[derive(Debug, Clone, Copy)]
pub struct RecordPicture {
    /// Index into the record list.
    pub record: usize,
    /// Animation group, or `CAN_BANK` / `TOKEN_BANK`.
    pub group: u32,
    /// Index into the group's frames.
    pub frame: usize,
    /// The square it is drawn on (a vehicle part's own square).
    pub cell: [i32; 3],
    /// Picture's top-left corner on screen (y down), zoom 1.
    pub left: i32,
    pub top: i32,
    /// Drawn right after this many tile pictures (`draw::Placement`s): all
    /// tiles of squares behind it and of its own square up to its level.
    pub after: usize,
}

/// The `data/animation` folder for a map folder (`data/maps/<map>`).
pub fn anim_dir(map: &MapState) -> std::path::PathBuf {
    map.dir.join("..").join("..").join("animation")
}

/// Load a group: `anim_NNN.txt`, or a shared bank `data/shared/can.txt`
/// / `token.txt` (next to the animation folder).
fn load_group(anim_dir: &std::path::Path, gid: u32) -> Result<AnimGroup, LoadError> {
    let bank = match gid {
        CAN_BANK => "can",
        TOKEN_BANK => "token",
        _ => return AnimGroup::load(anim_dir, gid),
    };
    let dir = anim_dir.join("..").join("shared");
    let f = crate::text::read(&dir.join(format!("{bank}.txt")))?;
    AnimGroup::from_file(&f, &dir, gid)
}

/// Pictures for the records' parts. Groups are loaded once each (into
/// `groups`). A part whose frame is a 1 x 1 placeholder is left out (most
/// vehicle parts are empty for a given facing). `problems` lists parts the
/// game's rule finds no frame for, groups that cannot be loaded and records
/// left with no picture at all (drawn as markers).
pub fn pictures(
    records: &[Record],
    anim_dir: &std::path::Path,
    placements: &[crate::draw::Placement],
    groups: &mut HashMap<u32, AnimGroup>,
    problems: &mut Vec<String>,
) -> Vec<RecordPicture> {
    let mut failed: HashMap<u32, String> = HashMap::new();
    let mut out = Vec::new();
    for (ri, r) in records.iter().enumerate() {
        let before = out.len();
        for part in &r.parts {
            let gid = part.group;
            if !groups.contains_key(&gid) && !failed.contains_key(&gid) {
                match load_group(anim_dir, gid) {
                    Ok(g) => {
                        groups.insert(gid, g);
                    }
                    Err(e) => {
                        failed.insert(gid, e.to_string());
                    }
                }
            }
            let name = match gid {
                CAN_BANK => "canister bank".to_string(),
                TOKEN_BANK => "token bank".to_string(),
                _ => format!("animation group {gid}"),
            };
            let Some(g) = groups.get(&gid) else {
                problems.push(format!("{} {}: {name} not loaded: {}", r.kind.name(), r.id, failed[&gid]));
                continue;
            };
            let Some(frame) = choose_frame(g, part.want) else {
                problems.push(format!("{} {}: {name} has no frame for {:?}", r.kind.name(), r.id, part.want));
                continue;
            };
            if !is_real(g, frame) {
                continue;
            }
            let f = g.frames[frame];
            let [x, y, level] = part.cell;
            let a = crate::draw::anchor(x, y, level);
            let key = (x + y, x, level);
            let after = placements.partition_point(|p| {
                let [px, py, pl] = p.square;
                (px + py, px, pl) <= key
            });
            out.push(RecordPicture {
                record: ri,
                group: gid,
                frame,
                cell: part.cell,
                left: a[0] + f.offset[0],
                top: a[1] + f.offset[1],
                after,
            });
        }
        if !r.parts.is_empty() && out.len() == before {
            problems.push(format!("{} {}: no real picture in any of its {} parts", r.kind.name(), r.id, r.parts.len()));
        }
    }
    // Back squares first; on one square, tokens first and in the game's
    // order (stable: the rest keep record order).
    out.sort_by_key(|p| {
        let [x, y, l] = p.cell;
        (p.after, x + y, x, l, records[p.record].kind.draw_rank())
    });
    out
}
