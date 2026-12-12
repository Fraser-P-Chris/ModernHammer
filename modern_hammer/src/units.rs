//! Units from `units.txt`, as far as the editor needs them for health
//! bars (EDITOR_FEATURES.md A9): where each unit stands, which cells it
//! fills, and its health. Read only; the file itself is still saved
//! exactly as it was read (A6).
//!
//! Pure data, no Bevy, so it can be tested without a window.

use crate::text::{self, LoadError, TextFile};

/// One placed unit (`[unit uN]`, MAP_FORMAT §8).
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// Block id, e.g. `u0`.
    pub id: String,
    pub name: String,
    /// Character type name, e.g. `chaos_cultist` (DESIGN.md §2 list).
    pub kind: String,
    /// The square it stands on: x, y, level.
    pub pos: [i32; 3],
    /// Every cell the unit fills (`covers`), always including `pos`.
    pub cells: Vec<[i32; 3]>,
    pub health: i32,
    pub max_health: i32,
}

/// Character types that are not real units: records the original editor
/// left in the file (DESIGN.md §2, "type 0 records are deleted units").
const NOT_UNITS: [&str; 2] = ["deleted", "not_initialised"];

impl Unit {
    /// How full the health bar is: health / max health, kept within
    /// 0–1. A unit with max health 0 counts as empty.
    pub fn health_fraction(&self) -> f32 {
        if self.max_health <= 0 {
            return 0.0;
        }
        (self.health as f32 / self.max_health as f32).clamp(0.0, 1.0)
    }

    /// Does the unit fill this cell?
    pub fn fills(&self, cell: [i32; 3]) -> bool {
        self.cells.contains(&cell)
    }

    /// The highest level the unit reaches.
    pub fn top_level(&self) -> i32 {
        self.cells.iter().map(|c| c[2]).max().unwrap_or(self.pos[2])
    }

    /// Middle of the squares it covers (x, y), for centring its bar.
    pub fn middle(&self) -> [f32; 2] {
        let n = self.cells.len().max(1) as f32;
        let sx: i32 = self.cells.iter().map(|c| c[0]).sum();
        let sy: i32 = self.cells.iter().map(|c| c[1]).sum();
        [sx as f32 / n, sy as f32 / n]
    }
}

/// Read the units of a parsed `units.txt`. Deleted records are left out.
/// No file (an older map folder) gives no units.
pub fn read(f: Option<&TextFile>) -> Result<Vec<Unit>, LoadError> {
    let Some(f) = f else { return Ok(Vec::new()) };
    let path = &f.path;
    let mut out = Vec::new();
    for b in f.blocks.iter().filter(|b| b.kind == "unit") {
        let kind = b.get("type").map(|e| e.value.clone()).unwrap_or_default();
        if NOT_UNITS.contains(&kind.as_str()) {
            continue;
        }
        let p = text::numbers::<i32>(b.need("pos", path)?, 3, path)?;
        let pos = [p[0], p[1], p[2]];
        let number = |key: &str| -> Result<i32, LoadError> { Ok(text::numbers::<i32>(b.need(key, path)?, 1, path)?[0]) };
        let health = number("health")?;
        let max_health = number("max_health")?;
        let mut cells = vec![pos];
        if let Some(e) = b.get("covers") {
            for word in e.value.split_whitespace().filter(|w| *w != "-") {
                let bad = || LoadError::new(path, Some(e.line), format!("`covers`: {word:?} is not x,y,level"));
                let v: Vec<i32> = word.split(',').map(|n| n.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                let [x, y, l] = v[..] else { return Err(bad()) };
                if !cells.contains(&[x, y, l]) {
                    cells.push([x, y, l]);
                }
            }
        }
        let name = b.get("name").map(|e| e.value.clone()).unwrap_or_default();
        out.push(Unit { id: b.id(), name, kind, pos, cells, health, max_health });
    }
    Ok(out)
}

/// When health bars are drawn (A9). Not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HealthBars {
    /// On every shown unit.
    All,
    /// Only on selected units and units filling the 3D cursor's cell.
    #[default]
    SelectedAndCursor,
    Off,
}

impl HealthBars {
    pub const ALL: [HealthBars; 3] = [HealthBars::All, HealthBars::SelectedAndCursor, HealthBars::Off];

    pub fn name(self) -> &'static str {
        match self {
            HealthBars::All => "all units",
            HealthBars::SelectedAndCursor => "selected + under cursor",
            HealthBars::Off => "off",
        }
    }

    /// The next mode, for the F2 key.
    pub fn next(self) -> HealthBars {
        match self {
            HealthBars::All => HealthBars::SelectedAndCursor,
            HealthBars::SelectedAndCursor => HealthBars::Off,
            HealthBars::Off => HealthBars::All,
        }
    }
}

/// Which units get a health bar: indices into `units`. Units above the
/// current level are hidden like the map is, so they get none.
pub fn with_bars(
    units: &[Unit],
    mode: HealthBars,
    level: i32,
    selected: &[usize],
    cursor: Option<[i32; 3]>,
) -> Vec<usize> {
    (0..units.len())
        .filter(|&i| units[i].pos[2] <= level)
        .filter(|&i| match mode {
            HealthBars::All => true,
            HealthBars::SelectedAndCursor => {
                selected.contains(&i) || cursor.is_some_and(|c| units[i].fills(c))
            }
            HealthBars::Off => false,
        })
        .collect()
}

/// Units filling a cell (indices), for selecting with a click.
pub fn units_at(units: &[Unit], cell: [i32; 3]) -> Vec<usize> {
    (0..units.len()).filter(|&i| units[i].fills(cell)).collect()
}

/// A click on the cursor cell (A9 selection). Without Ctrl the selection
/// becomes the units there (nothing, on an empty cell). With Ctrl each of
/// those units is added, or removed if it was already selected.
pub fn click_select(selected: &mut Vec<usize>, here: &[usize], ctrl: bool) {
    if !ctrl {
        *selected = here.to_vec();
        return;
    }
    for &i in here {
        if let Some(at) = selected.iter().position(|&s| s == i) {
            selected.remove(at);
        } else {
            selected.push(i);
        }
    }
}

/// Bar colour for a fill fraction, as sRGB 0–1: red when empty, yellow
/// at half, green when full.
pub fn bar_colour(fraction: f32) -> [f32; 3] {
    let f = fraction.clamp(0.0, 1.0);
    const RED: [f32; 3] = [0.85, 0.15, 0.1];
    const YELLOW: [f32; 3] = [0.95, 0.8, 0.1];
    const GREEN: [f32; 3] = [0.2, 0.8, 0.2];
    let (a, b, t) = if f < 0.5 { (RED, YELLOW, f * 2.0) } else { (YELLOW, GREEN, (f - 0.5) * 2.0) };
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// The ids of the selected units (`selected`: places in `units`), to find
/// them again after the unit list was read anew (B11 fix: a deleted unit
/// shortens the list, so old places can point past its end).
pub fn selected_ids(units: &[Unit], selected: &[usize]) -> Vec<String> {
    selected.iter().filter_map(|&i| units.get(i)).map(|u| u.id.clone()).collect()
}

/// The places in `units` of the units with these ids, in the same order;
/// ids no longer there are left out.
pub fn reselect(units: &[Unit], ids: &[String]) -> Vec<usize> {
    ids.iter().filter_map(|id| units.iter().position(|u| &u.id == id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn units(src: &str) -> Vec<Unit> {
        read(Some(&text::parse(Path::new("units.txt"), src.to_string()).unwrap())).unwrap()
    }

    const TWO: &str = "format = 1\n\n\
        [unit u0]\npos = 5 6 0\ntype = chaos_cultist\nname = A\nmax_health = 20\nhealth = 15\n\
        covers = 5,6,0 5,6,1 - -\n\n\
        [unit u1]\npos = 9 9 2\ntype = deleted\nmax_health = 0\nhealth = 0\n\n\
        [unit u2]\npos = 7 7 1\ntype = captain\nname = B\nmax_health = 10\nhealth = 30\n\
        covers = 7,7,1 8,7,1 7,8,1 8,8,1 7,7,2 8,7,2 7,8,2 8,8,2\n";

    #[test]
    fn reads_units_and_leaves_out_deleted_ones() {
        let u = units(TWO);
        assert_eq!(u.len(), 2);
        assert_eq!((u[0].id.as_str(), u[0].pos, u[0].health, u[0].max_health), ("u0", [5, 6, 0], 15, 20));
        assert_eq!(u[0].cells, vec![[5, 6, 0], [5, 6, 1]]);
        assert_eq!(u[0].top_level(), 1);
        assert_eq!(u[1].id, "u2");
        assert_eq!(u[1].cells.len(), 8);
        assert_eq!(u[1].middle(), [7.5, 7.5]);
        assert_eq!(u[1].top_level(), 2);
    }

    #[test]
    fn no_units_file_means_no_units() {
        assert!(read(None).unwrap().is_empty());
    }

    #[test]
    fn missing_health_gives_file_and_line() {
        let f = text::parse(Path::new("units.txt"), "format = 1\n\n[unit u0]\npos = 1 1 0\nmax_health = 3\n".into()).unwrap();
        let e = read(Some(&f)).unwrap_err();
        assert_eq!(e.line, Some(3));
        assert!(e.message.contains("health"), "{e}");
    }

    #[test]
    fn health_fraction_stays_between_0_and_1() {
        let u = units(TWO);
        assert_eq!(u[0].health_fraction(), 0.75);
        assert_eq!(u[1].health_fraction(), 1.0); // health above max
        let mut dead = u[0].clone();
        dead.health = -4;
        assert_eq!(dead.health_fraction(), 0.0);
        dead.max_health = 0;
        assert_eq!(dead.health_fraction(), 0.0);
    }

    #[test]
    fn which_units_get_bars_in_each_mode() {
        let u = units(TWO);
        // All: every unit up to the current level.
        assert_eq!(with_bars(&u, HealthBars::All, 6, &[], None), vec![0, 1]);
        assert_eq!(with_bars(&u, HealthBars::All, 0, &[], None), vec![0]);
        assert!(with_bars(&u, HealthBars::Off, 6, &[0, 1], Some([5, 6, 0])).is_empty());
        // Selected + cursor.
        let m = HealthBars::SelectedAndCursor;
        assert!(with_bars(&u, m, 6, &[], None).is_empty());
        assert_eq!(with_bars(&u, m, 6, &[1], None), vec![1]);
        // The cursor in the upper cell of u0, or in any cell of u2.
        assert_eq!(with_bars(&u, m, 6, &[], Some([5, 6, 1])), vec![0]);
        assert_eq!(with_bars(&u, m, 6, &[], Some([8, 8, 2])), vec![1]);
        assert!(with_bars(&u, m, 6, &[], Some([5, 6, 2])).is_empty());
        assert_eq!(with_bars(&u, m, 6, &[0], Some([8, 7, 1])), vec![0, 1]);
        // A selected unit above the current level stays hidden.
        assert!(with_bars(&u, m, 0, &[1], None).is_empty());
    }

    #[test]
    fn clicks_select_replace_add_and_remove() {
        let mut s = vec![];
        click_select(&mut s, &[0], false);
        assert_eq!(s, vec![0]);
        click_select(&mut s, &[2], true);
        assert_eq!(s, vec![0, 2]);
        click_select(&mut s, &[0], true);
        assert_eq!(s, vec![2]);
        click_select(&mut s, &[], true);
        assert_eq!(s, vec![2]);
        click_select(&mut s, &[], false);
        assert!(s.is_empty());
    }

    #[test]
    fn modes_cycle_through_all_three() {
        let mut m = HealthBars::default();
        let mut seen = vec![];
        for _ in 0..3 {
            seen.push(m);
            m = m.next();
        }
        assert_eq!(m, HealthBars::default());
        assert!(HealthBars::ALL.iter().all(|x| seen.contains(x)));
    }

    #[test]
    fn bar_colour_runs_red_yellow_green() {
        let [r0, g0, _] = bar_colour(0.0);
        let [r1, g1, _] = bar_colour(1.0);
        assert!(r0 > g0 && g1 > r1);
        assert_eq!(bar_colour(0.5), [0.95, 0.8, 0.1]);
        assert_eq!(bar_colour(-1.0), bar_colour(0.0));
    }

    #[test]
    fn sample_units_file_reads() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples/data/maps/chapter01/units.txt");
        let u = units(&std::fs::read_to_string(p).unwrap());
        assert_eq!(u.len(), 6);
        assert!(u.iter().all(|u| u.cells.len() == 2 && u.top_level() == 1));
    }

    #[test]
    fn selection_follows_units_by_id_after_a_delete() {
        let unit = |id: &str| Unit {
            id: id.into(),
            name: String::new(),
            kind: "chaos_cultist".into(),
            pos: [0, 0, 0],
            cells: vec![[0, 0, 0]],
            health: 1,
            max_health: 1,
        };
        let before = vec![unit("u0"), unit("u1"), unit("u2")];
        let ids = selected_ids(&before, &[2, 0, 7]);
        assert_eq!(ids, vec!["u2".to_string(), "u0".to_string()]);
        // u1 deleted: u2 moves to place 1.
        let after = vec![unit("u0"), unit("u2")];
        assert_eq!(reselect(&after, &ids), vec![1, 0]);
        // u2 deleted: it is no longer selected.
        assert_eq!(reselect(&[unit("u0")], &ids), vec![0]);
    }
}
