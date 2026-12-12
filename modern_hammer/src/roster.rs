//! Characters and squads (EDITOR_FEATURES B11): new characters made the
//! way the original Scenario Builder makes them (DESIGN §4.4, "A new
//! character in the Scenario Builder"), squads with their premade
//! reinforcement reactor, and moving and turning characters.

use std::collections::HashMap;
use std::path::Path;

use crate::edit::{Change, Command, find_record};
use crate::map::MapState;
use crate::text::{self, Block, Entry};

/// One character type (DESIGN §4.4): its word in `units.txt`, side,
/// stats group in `random_characters.txt`, armour, honours, animation
/// group, squad type, and whether it fills 3 × 3 × 3 squares.
#[derive(Debug, Clone, Copy)]
pub struct CharType {
    pub word: &'static str,
    pub chaos: bool,
    pub stats: &'static str,
    pub armour: &'static str,
    pub honours: bool,
    pub group: u32,
    pub squad_type: u8,
    pub big: bool,
}

#[allow(clippy::too_many_arguments)] // one row of the table below
const fn ct(
    word: &'static str,
    chaos: bool,
    stats: &'static str,
    armour: &'static str,
    honours: bool,
    group: u32,
    squad_type: u8,
    big: bool,
) -> CharType {
    CharType { word, chaos, stats, armour, honours, group, squad_type, big }
}

/// The 23 character types, in type-number order (1–23).
pub const TYPES: [CharType; 23] = [
    ct("tactical_marine", false, "marine", "power", false, 1, 2, false),
    ct("assault_marine", false, "marine", "power", false, 3, 3, false),
    ct("devastator_marine", false, "marine", "power", false, 5, 4, false),
    ct("terminator", false, "marine", "terminator", true, 6, 1, false),
    ct("apothecary", false, "apothecary", "power", false, 8, 7, false),
    ct("techmarine", false, "techmarine", "power", false, 9, 6, false),
    ct("chaplain", false, "marine_chaplain", "power", false, 10, 8, false),
    ct("librarian", false, "librarian", "power", false, 11, 5, false),
    ct("captain", false, "marine_captain", "power", false, 12, 9, false),
    ct("chaos_space_marine", true, "chaos_marine", "power", false, 13, 10, false),
    ct("chaos_lord", true, "chaos_lord", "power", false, 14, 13, false),
    ct("chaos_chaplain", true, "chaos_chaplain", "power", false, 15, 14, false),
    ct("chaos_sorcerer", true, "sorcerer", "power", false, 16, 15, false),
    ct("chaos_terminator", true, "chaos_terminator", "terminator", true, 17, 12, false),
    ct("khorne_berzerker", true, "khorne_berzerker", "power", false, 18, 11, false),
    ct("bloodthirster", true, "bloodthirster", "bloodthirster", false, 198, 16, true),
    ct("bloodletter", true, "bloodletter", "daemonic_aura", false, 20, 17, false),
    ct("flesh_hound", true, "flesh_hound", "daemonic_aura", false, 21, 18, false),
    ct("lord_of_change", true, "lord_of_change", "daemonic_aura", false, 217, 19, true),
    ct("flamer_of_tzeentch", true, "flamer", "daemonic_aura", false, 23, 20, false),
    ct("pink_horror", true, "pink_horror", "horror", false, 24, 21, false),
    ct("blue_horror", true, "blue_horror", "horror", false, 25, 23, false),
    ct("chaos_cultist", true, "chaos_cultist", "primitive", false, 26, 22, false),
];

pub fn char_type(word: &str) -> Option<&'static CharType> {
    TYPES.iter().find(|t| t.word == word)
}

/// Armour rating and protection bytes by armour type (FUN_0040B090).
fn armour(word: &str) -> (u32, &'static str) {
    match word {
        "terminator" | "bloodthirster" => (110, "0000003c0000003c 00*59"),
        "daemonic_aura" => (30, "0000003c 00*63"),
        "primitive" => (10, "0000003c 00*63"),
        "horror" => (0, "0000003c 00*63"),
        _ => (40, "0000003c 00*63"),
    }
}

/// A stat range `lo-hi`, or a single number.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub ranges: HashMap<String, (u32, u32)>,
    pub values: HashMap<String, String>,
}

/// The rules a new character needs: stats per (group, level) and names.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub stats: HashMap<(String, u8), Stats>,
    pub ultramarine_names: Vec<String>,
    pub chaos_names: Vec<String>,
}

impl Rules {
    /// Read `random_characters.txt` and `names.txt` from `rules_dir`.
    pub fn load(rules_dir: &Path) -> Result<Rules, String> {
        let rc = text::read(&rules_dir.join("random_characters.txt")).map_err(|e| e.to_string())?;
        let mut rules = Rules::default();
        for b in &rc.blocks {
            if b.kind != "character" || b.args.len() != 2 {
                continue;
            }
            let level: u8 = b.args[1].parse().map_err(|_| format!("random_characters.txt line {}: bad level", b.line))?;
            let mut s = Stats::default();
            for e in &b.entries {
                match e.value.split_once('-') {
                    Some((lo, hi)) if lo.parse::<u32>().is_ok() && hi.parse::<u32>().is_ok() => {
                        s.ranges.insert(e.key.clone(), (lo.parse().unwrap(), hi.parse().unwrap()));
                    }
                    _ => {
                        s.values.insert(e.key.clone(), e.value.clone());
                    }
                }
            }
            rules.stats.insert((b.args[0].clone(), level), s);
        }
        let names = text::read(&rules_dir.join("names.txt")).map_err(|e| e.to_string())?;
        for b in &names.blocks {
            let list: Vec<String> = b.entries.iter().filter(|e| e.key == "name").map(|e| e.value.clone()).collect();
            match b.id().as_str() {
                "ultramarine" => rules.ultramarine_names = list,
                "chaos" => rules.chaos_names = list,
                _ => {}
            }
        }
        if rules.stats.is_empty() || rules.ultramarine_names.is_empty() || rules.chaos_names.is_empty() {
            return Err(format!("{}: no character stats or names found", rules_dir.display()));
        }
        Ok(rules)
    }

    /// The rules folder of a map folder: `<data>/rules`.
    pub fn dir_for(map_dir: &Path) -> std::path::PathBuf {
        map_dir.join("..").join("..").join("rules")
    }
}

/// A small random number source (xorshift), so tests can fix the seed.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Default for Rng {
    fn default() -> Rng {
        Rng::from_time()
    }
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }

    pub fn from_time() -> Rng {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
        Rng::new(t as u64)
    }

    /// A whole number from 0 to n − 1.
    pub fn below(&mut self, n: u32) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        if n == 0 { 0 } else { (x % n as u64) as u32 }
    }
}

/// The 27 squares a big daemon covers, from its square, in the order of
/// the campaign data (map 13 u0).
const BIG: [[i32; 3]; 27] = [
    [-1, -1, 2], [-1, 0, 2], [0, 0, 2], [0, -1, 2], [-1, 1, 2], [0, 1, 2], [1, 1, 2], [1, 0, 2], [1, -1, 2],
    [-1, 1, 1], [0, 1, 1], [1, 1, 1], [1, 0, 1], [1, -1, 1],
    [-1, 1, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0], [1, -1, 0], [-1, -1, 0], [-1, 0, 0], [0, 0, 0], [0, -1, 0],
    [-1, -1, 1], [-1, 0, 1], [0, 0, 1], [0, -1, 1],
];

const BLOCKS_NORMAL: &str = "00402000 00002010";
const BLOCKS_BIG: &str = "000361b0 00036db6 0003ffff 0003f1f8 00006c36 00007e3f 0000361b 0001b6db 0001b0d8 00d86c36 00fc7e3f 006c361b 036db6db 0361b0d8 00d86c00 00fc7e00 006c3600 036db600 0361b000 06c36000 06db6c00 07fffe00 07e3f000 06c361b0 06db6db6 07ffffff 07e3f1f8";

/// The squares a character of this size covers, standing on `pos`.
pub fn squares(pos: [i32; 3], big: bool) -> Vec<[i32; 3]> {
    if big {
        BIG.iter().map(|d| [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]).collect()
    } else {
        vec![pos, [pos[0], pos[1], pos[2] + 1]]
    }
}

/// `covers` text: 27 places, `x,y,z` or `-`.
fn covers_text(squares: &[[i32; 3]]) -> String {
    let mut t: Vec<String> = squares.iter().map(|s| format!("{},{},{}", s[0], s[1], s[2])).collect();
    t.resize(27, "-".into());
    t.join(" ")
}

/// The squares in a `covers` value.
pub fn parse_covers(value: &str) -> Vec<[i32; 3]> {
    value
        .split(' ')
        .filter_map(|t| {
            let n: Vec<i32> = t.split(',').filter_map(|v| v.parse().ok()).collect();
            (n.len() == 3).then(|| [n[0], n[1], n[2]])
        })
        .collect()
}

/// Which unit (block index in `units.txt`) covers each square; deleted
/// units are left out. `skip`: a unit not to count (the one moving).
pub fn taken(map: &MapState, skip: Option<usize>) -> HashMap<[i32; 3], usize> {
    let mut out = HashMap::new();
    if let Some(f) = map.files.get("units.txt") {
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

/// The unit (block index) covering `square`, if any.
pub fn unit_at(map: &MapState, square: [i32; 3]) -> Option<usize> {
    taken(map, None).get(&square).copied()
}

/// Check that a character can stand on these squares.
fn check_squares(map: &MapState, sq: &[[i32; 3]], skip: Option<usize>) -> Result<(), String> {
    let taken = taken(map, skip);
    for s in sq {
        if map.index(s[0], s[1], s[2]).is_none() {
            return Err(format!("{} {} level {} is off the map", s[0], s[1], s[2]));
        }
        if let Some(&u) = taken.get(s) {
            let id = map.files["units.txt"].blocks[u].id();
            return Err(format!("{} {} level {} is taken by {id}", s[0], s[1], s[2]));
        }
    }
    // Nor where a vehicle stands (B12).
    if let Some(v) = crate::vehicles::vehicle_on(map, sq, None) {
        return Err(format!("{v} stands there"));
    }
    Ok(())
}

/// The next free number for ids `<prefix><n>` in `file`.
pub fn next_number(map: &MapState, file: &str, prefix: &str) -> u32 {
    map.files
        .get(file)
        .map(|f| f.blocks.iter().filter_map(|b| b.id().strip_prefix(prefix)?.parse::<u32>().ok()).max().map_or(0, |n| n + 1))
        .unwrap_or(0)
}

fn entry(key: &str, value: impl Into<String>) -> Entry {
    Entry { key: key.into(), value: value.into(), line: 0 }
}

fn block(kind: &str, id: String, entries: Vec<Entry>) -> Block {
    Block { kind: kind.into(), args: vec![id], line: 0, entries, rows: Vec::new() }
}

/// The record block of a new character (DESIGN §4.4).
pub fn new_unit(
    rules: &Rules,
    rng: &mut Rng,
    t: &CharType,
    level: u8,
    pos: [i32; 3],
    squad: u32,
    id: String,
) -> Result<Block, String> {
    let st = rules.stats.get(&(t.stats.to_string(), level)).ok_or_else(|| format!("no stats for {} level {level}", t.stats))?;
    let mut roll = |k: &str| -> Result<String, String> {
        let (lo, hi) = *st.ranges.get(k).ok_or_else(|| format!("no {k} range for {} level {level}", t.stats))?;
        Ok((lo + rng.below(hi.saturating_sub(lo) + 1)).to_string())
    };
    let ws = roll("weapon_skill")?;
    let bs = roll("ballistic_skill")?;
    let health = roll("health")?;
    let ld = roll("leadership")?;
    let to = roll("toughness")?;
    let sg = roll("strength")?;
    let ap = roll("action_points")?;
    let init = roll("initiative")?;
    let value = |k: &str| st.values.get(k).cloned().unwrap_or_else(|| "0".into());
    let names = if t.chaos { &rules.chaos_names } else { &rules.ultramarine_names };
    let name = names[rng.below(names.len() as u32) as usize].clone();
    let honours = t.honours || value("terminator_honours") == "yes";
    let (rating, protection) = armour(t.armour);
    let odd = rng.below(6);
    // Powers (FUN_0040CEF0).
    let mut powers: Vec<u32> = Vec::new();
    match t.word {
        "librarian" | "chaos_sorcerer" => {
            while powers.len() < level as usize + 1 {
                let p = match rng.below(10) {
                    2 => 3,
                    4 => 5,
                    r @ 7..=9 => r + 15,
                    r => r,
                };
                if !powers.contains(&p) {
                    powers.push(p);
                }
            }
        }
        "lord_of_change" => powers = vec![22, 23, 24],
        _ => {}
    }
    let mut spells: Vec<String> = powers.iter().map(u32::to_string).collect();
    spells.resize(4, "-".into());
    let mut blocks = vec![if t.big { BLOCKS_BIG.to_string() } else { BLOCKS_NORMAL.to_string() }];
    let words = if t.big { 27 } else { 2 };
    blocks.extend(std::iter::repeat_n("00000000".to_string(), 27 - words));
    let blocks = blocks.join(" ");
    let none12 = ["none"; 12].join(" ");
    let e = vec![
        entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
        entry("raw_0003", "00"),
        entry("facing", "4"),
        entry("class", "unit"),
        entry("raw_0006", "0000"),
        entry("animation_id", "0"),
        entry("animation_group", t.group.to_string()),
        entry("animation_state", "00000000 00000000"),
        entry("raw_0016", "00*30 020000000000000032 00*151"),
        entry("selected_weapon", "0"),
        entry("type", t.word),
        entry("name", name),
        entry("weapon_skill", ws),
        entry("ballistic_skill", bs),
        entry("max_health", health.clone()),
        entry("leadership", ld),
        entry("toughness", to),
        entry("strength", sg),
        entry("max_action_points", ap),
        entry("rank", level.to_string()),
        entry("raw_012f", "00"),
        entry("health", health),
        entry("action_points", "0"),
        entry("terminator_honours", if honours { "1" } else { "0" }),
        entry("raw_0138", "00*16"),
        entry("armour_type", t.armour),
        entry("raw_0149", protection),
        entry("armour_rating", rating.to_string()),
        entry("raw_018e", "000000000000"),
        entry("experience", "0"),
        entry("kill_experience", value("kill_experience")),
        entry("raw_019a", "00"),
        entry("squad_place", "0"),
        entry("initiative", init),
        entry("attacks", value("hand_attacks")),
        entry("raw_019e", format!("00{odd:02x}0000")),
        entry("ranged_weapon", "none"),
        entry("clip", "none"),
        entry("equipment", none12),
        entry("spells_affecting", "- - - - - - - -"),
        entry("raw_01c6", "0000"),
        entry("alt_start", "-"),
        entry("character_trigger", "65535"),
        entry("melee_weapon", "none"),
        entry("jump_fuel", if t.word == "assault_marine" { "120" } else { "0" }),
        entry("known_spells", spells.join(" ")),
        entry("raw_01d6", "0000"),
        entry("fear_radius", value("fear_radius")),
        entry("terror_radius", value("terror_radius")),
        entry("covers", covers_text(&squares(pos, t.big))),
        entry("blocks_move", blocks.clone()),
        entry("blocks_sight", blocks),
        entry("squad", squad.to_string()),
        entry("raw_0321", if t.word == "flesh_hound" { "07" } else { "00" }),
        entry("reinforce_level_low", "0"),
        entry("reinforce_level_medium", "0"),
        entry("reinforce_level_high", "0"),
        entry("reinforce_chance_low", "100"),
        entry("reinforce_chance_medium", "100"),
        entry("reinforce_chance_high", "100"),
        entry("raw_0328", "ff*800 0000"),
        entry("colour_translation", "255"),
        entry("raw_064b", "00*65 ffffffff"),
        entry("extra_animation_id", "-1"),
        entry("raw_0694", "ff*8"),
    ];
    Ok(block("unit", id, e))
}

/// Where a new character goes: a new squad, or squad block `n` of
/// `squads.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SquadChoice {
    New,
    Existing(usize),
}

/// The squads a character of type `t` can join: (block, id, free slots).
pub fn squads_for(map: &MapState, t: &CharType) -> Vec<(usize, String, usize)> {
    let Some(f) = map.files.get("squads.txt") else { return Vec::new() };
    f.blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.get("type").is_some_and(|e| e.value == t.squad_type.to_string()))
        .map(|(i, b)| {
            let free = b.get("units").map_or(0, |e| e.value.split(' ').filter(|s| *s == "-").count());
            (i, b.id(), free)
        })
        .collect()
}

/// Place a new character of type `t` and `level` on `pos` (B11), in a
/// new squad (with its reactor) or an existing one.
pub fn place_unit(
    map: &MapState,
    rules: &Rules,
    rng: &mut Rng,
    t: &CharType,
    level: u8,
    pos: [i32; 3],
    squad: SquadChoice,
) -> Result<Command, String> {
    for f in ["units.txt", "squads.txt", "reactors.txt"] {
        if !map.files.contains_key(f) {
            return Err(format!("the map has no {f}"));
        }
    }
    check_squares(map, &squares(pos, t.big), None)?;
    let n = next_number(map, "units.txt", "u");
    let uid = format!("u{n}");
    let mut changes = Vec::new();
    let squad_no = match squad {
        SquadChoice::Existing(at) => {
            let b = map.files["squads.txt"].blocks.get(at).ok_or("that squad no longer exists")?;
            if b.get("type").is_none_or(|e| e.value != t.squad_type.to_string()) {
                return Err(format!("{} is not a squad of {}", b.id(), t.word));
            }
            let mut new = b.entries.clone();
            let units = new.iter_mut().rfind(|e| e.key == "units").ok_or("squad has no units")?;
            let mut slots: Vec<String> = units.value.split(' ').map(str::to_string).collect();
            let free = slots.iter().position(|s| s == "-").ok_or_else(|| format!("{} is full (5 characters)", b.id()))?;
            slots[free] = uid.clone();
            units.value = slots.join(" ");
            changes.push(Change::Keys { file: "squads.txt".into(), block: at, old: b.entries.clone(), new });
            b.id().strip_prefix('s').and_then(|v| v.parse().ok()).ok_or("squad id is not s<number>")?
        }
        SquadChoice::New => {
            let s = next_number(map, "squads.txt", "s");
            let r = next_number(map, "reactors.txt", "r");
            let squad = block(
                "squad",
                format!("s{s}"),
                vec![
                    entry("type", t.squad_type.to_string()),
                    entry("units", format!("{uid} - - - -")),
                    entry("reactor", r.to_string()),
                    entry("raw_0007", "00"),
                ],
            );
            let reactor = block(
                "reactor",
                format!("r{r}"),
                vec![
                    entry("pos", format!("{} {} {}", pos[0], pos[1], pos[2])),
                    entry("raw_0003", "00"),
                    entry("direction", "n"),
                    entry("class", "reactor"),
                    entry("raw_0006", "0000"),
                    entry("animation_id", "0"),
                    entry("animation_group", "0"),
                    entry("raw_000e", "00*38 020000000000000032000000"),
                    entry("enabled", "1"),
                    entry("type", "premade_reinforcement"),
                    entry("trap_weapon", "none"),
                    entry("auto_target", "0"),
                    entry("one_shot_per_turn", "0"),
                    entry("has_shot", "0"),
                    entry("record_message", "(empty)"),
                    entry("sound", "(empty)"),
                    entry("premade_squad", s.to_string()),
                    entry("premade_vehicle", "255"),
                    entry("squad_type", "0"),
                    entry("squad_level", "0"),
                    entry("ai_type", "0"),
                    entry("raw_015d", "000000"),
                ],
            );
            let at = map.files["squads.txt"].blocks.len();
            changes.push(Change::AddBlock { file: "squads.txt".into(), at, block: squad });
            let at = map.files["reactors.txt"].blocks.len();
            changes.push(Change::AddBlock { file: "reactors.txt".into(), at, block: reactor });
            s
        }
    };
    let unit = new_unit(rules, rng, t, level, pos, squad_no, uid.clone())?;
    let name = unit.get("name").map(|e| e.value.clone()).unwrap_or_default();
    let at = map.files["units.txt"].blocks.len();
    changes.insert(0, Change::AddBlock { file: "units.txt".into(), at, block: unit });
    Ok(Command {
        name: format!("Place {uid} {name} ({}, level {level}) in s{squad_no} at {} {} level {}", t.word, pos[0], pos[1], pos[2]),
        changes,
    })
}

/// Move unit block `at` by `delta`, with its covered squares (B11).
pub fn move_unit(map: &MapState, at: usize, delta: [i32; 3]) -> Result<Command, String> {
    let b = map.files.get("units.txt").and_then(|f| f.blocks.get(at)).ok_or("no such unit")?;
    let mut new = b.entries.clone();
    let pos = new.iter_mut().rfind(|e| e.key == "pos").ok_or("unit has no pos")?;
    let p: Vec<i32> = pos.value.split(' ').filter_map(|v| v.parse().ok()).collect();
    let np = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
    pos.value = format!("{} {} {}", np[0], np[1], np[2]);
    let covers = new.iter_mut().rfind(|e| e.key == "covers").ok_or("unit has no covers")?;
    let moved: Vec<[i32; 3]> = parse_covers(&covers.value).iter().map(|s| [s[0] + delta[0], s[1] + delta[1], s[2] + delta[2]]).collect();
    // Keep the same places in the 27-list (the `-` ones stay `-`).
    let mut k = 0;
    covers.value = covers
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
    let mut check: Vec<[i32; 3]> = moved.clone();
    check.push(np);
    check_squares(map, &check, Some(at)).map_err(|e| format!("{} cannot move: {e}", b.id()))?;
    let mut changes = vec![Change::Keys { file: "units.txt".into(), block: at, old: b.entries.clone(), new }];
    // Objectives about the character go with it (B15).
    if let Some(n) = b.id().strip_prefix('u').and_then(|n| n.parse().ok()) {
        changes.extend(crate::objectives::follow(map, "unit", n, np));
    }
    Ok(Command { name: format!("Move {} to {} {} level {}", b.id(), np[0], np[1], np[2]), changes })
}

/// Turn unit block `at` by `step` eighths (+1 = clockwise) (B11).
pub fn turn_unit(map: &MapState, at: usize, step: i32) -> Result<Command, String> {
    let b = map.files.get("units.txt").and_then(|f| f.blocks.get(at)).ok_or("no such unit")?;
    let mut new = b.entries.clone();
    let f = new.iter_mut().rfind(|e| e.key == "facing").ok_or("unit has no facing")?;
    let v: i32 = f.value.parse().unwrap_or(0);
    f.value = (v + step).rem_euclid(8).to_string();
    let to = f.value.clone();
    Ok(Command {
        name: format!("Turn {} to facing {to}", b.id()),
        changes: vec![Change::Keys { file: "units.txt".into(), block: at, old: b.entries.clone(), new }],
    })
}

/// The block index of unit `id`.
pub fn unit_block(map: &MapState, id: &str) -> Option<usize> {
    find_record(map, "units.txt", id)
}
