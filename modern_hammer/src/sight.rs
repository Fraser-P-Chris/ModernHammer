//! Line of sight (EDITOR_FEATURES A9): does a straight line from one
//! cell to another pass through anything that blocks sight, and where
//! does it first hit?
//!
//! Pure data, no Bevy. What is known about the original game is only the
//! data: every terrain type has 27 small "blocks sight" cells per square
//! (`[grid blocks_sight N]`, from `STOPSIGHT` in `Defs.dat`; EDITOR_SPEC
//! §1.3). The game's own sight routine has not been read yet (DESIGN §5),
//! so the way the line is traced here is **our own [unverified]**:
//!
//! - A square is a 1 × 1 × 1 box; its 27 small cells are a 3 × 3 × 3
//!   split of it. The line is walked through these small cells and stops
//!   at the first blocked one.
//! - The small cells of a square block sight if the floor, either wall or
//!   the object part standing on it has them marked.
//! - North is −y and west is −x (the grid's rows run like map rows,
//!   its columns like map columns).
//! - A floor also blocks a line that passes through it from one level to
//!   the next, unless its terrain type is `transparent`. Slopes are
//!   ignored: every floor is taken to be flat at the bottom of its cell.
//! - The line runs from the shooter to the target, each end over the
//!   middle of the unit's square, `EYE` above the bottom of its highest
//!   cell (a man-sized unit fills two cells, so about three quarters of
//!   its height). Units filling several squares side by side use `pos`.
//! - Nothing in the shooter's or the target's own square blocks (their
//!   own walls would otherwise always block), except the floors.
//! - Units do not block sight (their own blocking bits are not used yet).

use crate::map::{MapState, ObjectPart};
use crate::tileset::{TerrainType, Tileset};

/// Height of the line above a unit's level, in levels **[unverified]**.
pub const EYE: f32 = 0.5;

/// What in one square blocks sight.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellSight {
    /// The 27 small cells; bit `z * 9 + y * 3 + x` (each 0–2; z up from
    /// the bottom, y from north, x from west).
    pub mask: u32,
    /// The square has a floor that sight cannot pass through vertically.
    pub floor: bool,
}

/// Turn a blocking grid as written in the tileset (3 rows of
/// `"XXX ... ..."`: rows north/middle/south, groups bottom/middle/top,
/// characters west/centre/east) into `CellSight::mask` bits.
pub fn grid_mask(rows: &[String]) -> u32 {
    let mut mask = 0;
    for (y, row) in rows.iter().enumerate().take(3) {
        for (z, group) in row.split(' ').enumerate().take(3) {
            for (x, c) in group.chars().enumerate().take(3) {
                if c == 'X' {
                    mask |= 1 << (z * 9 + y * 3 + x);
                }
            }
        }
    }
    mask
}

/// Sight data for every terrain type of a tileset: (mask, transparent).
pub fn type_masks(ts: &Tileset) -> std::collections::HashMap<i32, (u32, bool)> {
    ts.types.iter().map(|(&n, t): (&i32, &TerrainType)| (n, (grid_mask(&t.blocks_sight), t.flags.iter().any(|f| f == "transparent")))).collect()
}

/// What blocks sight in square (x, y, level). Squares off the map block
/// nothing. `objects` is `MapState::object_layer`, `types` is `type_masks`.
pub fn cell_sight(
    map: &MapState,
    ts: &Tileset,
    objects: &[Option<ObjectPart>],
    types: &std::collections::HashMap<i32, (u32, bool)>,
    [x, y, level]: [i32; 3],
) -> CellSight {
    let Some(i) = map.index(x, y, level) else { return CellSight::default() };
    let t = map.terrain[i];
    let lookup = |tile: u16| types.get(&ts.tile(tile as usize).terrain_type).copied().unwrap_or((0, false));
    let mut out = CellSight::default();
    if let Some(f) = t[0] {
        let (m, transparent) = lookup(f);
        out.mask |= m;
        out.floor = !transparent;
    }
    for tile in [t[1], t[2], objects[i].map(|o| o.tile)].into_iter().flatten() {
        out.mask |= lookup(tile).0;
    }
    out
}

/// The point the line starts or ends at for a unit standing on square
/// (x, y) whose highest cell is on `level`.
pub fn eye_point([x, y, level]: [i32; 3]) -> [f32; 3] {
    [x as f32 + 0.5, y as f32 + 0.5, level as f32 + EYE]
}

/// Walk the straight line from `from` to `to` (points in squares: square
/// (x, y, l) spans x..x+1, y..y+1, l..l+1) and return the first point
/// where it meets something that blocks sight, or `None` if it gets
/// through. Squares for which `skip` is true only block with their floor.
pub fn first_block(
    from: [f32; 3],
    to: [f32; 3],
    mut skip: impl FnMut([i32; 3]) -> bool,
    mut cell: impl FnMut([i32; 3]) -> CellSight,
) -> Option<[f32; 3]> {
    // Work in small cells: 3 per square along each axis.
    let a = from.map(|v| v * 3.0);
    let b = to.map(|v| v * 3.0);
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let mut v = a.map(|c| c.floor() as i32);
    let end = b.map(|c| c.floor() as i32);
    let mut step = [0i32; 3];
    let mut t_max = [f32::INFINITY; 3];
    let mut t_delta = [f32::INFINITY; 3];
    for k in 0..3 {
        if d[k] > 0.0 {
            step[k] = 1;
            t_max[k] = ((v[k] + 1) as f32 - a[k]) / d[k];
            t_delta[k] = 1.0 / d[k];
        } else if d[k] < 0.0 {
            step[k] = -1;
            t_max[k] = (v[k] as f32 - a[k]) / d[k];
            t_delta[k] = -1.0 / d[k];
        }
    }
    let at = |t: f32| [(a[0] + d[0] * t) / 3.0, (a[1] + d[1] * t) / 3.0, (a[2] + d[2] * t) / 3.0];
    let square = |v: [i32; 3]| v.map(|c| c.div_euclid(3));
    let mut t = 0.0f32;
    // Safety limit: a line across a whole map is well under this.
    for _ in 0..10_000 {
        let sq = square(v);
        if !skip(sq) {
            let sub = v.map(|c| c.rem_euclid(3));
            let bit = 1u32 << (sub[2] * 9 + sub[1] * 3 + sub[0]);
            if cell(sq).mask & bit != 0 {
                return Some(at(t));
            }
        }
        if v == end {
            return None;
        }
        let k = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            0
        } else if t_max[1] <= t_max[2] {
            1
        } else {
            2
        };
        if t_max[k] > 1.0 {
            return None;
        }
        t = t_max[k];
        let old = v[k];
        v[k] += step[k];
        t_max[k] += t_delta[k];
        // Crossing from one level to the next: the upper square's floor.
        if k == 2 && old.div_euclid(3) != v[2].div_euclid(3) {
            let upper = old.max(v[2]).div_euclid(3);
            let [x, y, _] = square(v);
            if cell([x, y, upper]).floor {
                return Some(at(t));
            }
        }
    }
    None
}

/// Where a point in squares is drawn on screen (y down), zoom 1; the
/// same projection as `draw::square_centre` (the middle of a floor
/// diamond is the point (x + 0.5, y + 0.5, level)).
pub fn to_screen(p: [f32; 3], floor_origin: [i32; 2]) -> [f32; 2] {
    use crate::draw::{HALF_H, HALF_W, LEVEL_H, square_centre};
    let c = square_centre(0, 0, 0, floor_origin);
    let (u, w) = (p[0] - 0.5, p[1] - 0.5);
    [
        c[0] as f32 + (u - w) * HALF_W as f32,
        c[1] as f32 + (u + w) * HALF_H as f32 - p[2] * LEVEL_H as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A test world: masks and floors by square; everything else empty.
    struct World {
        cells: HashMap<[i32; 3], CellSight>,
    }

    impl World {
        fn new() -> World {
            World { cells: HashMap::new() }
        }
        fn put(mut self, sq: [i32; 3], rows: [&str; 3], floor: bool) -> World {
            let rows: Vec<String> = rows.iter().map(|r| r.to_string()).collect();
            self.cells.insert(sq, CellSight { mask: grid_mask(&rows), floor });
            self
        }
        fn floor(self, sq: [i32; 3]) -> World {
            self.put(sq, ["... ... ...", "... ... ...", "... ... ..."], true)
        }
        fn look(&self, from: [i32; 3], to: [i32; 3]) -> Option<[f32; 3]> {
            first_block(eye_point(from), eye_point(to), |s| s == from || s == to, |s| {
                self.cells.get(&s).copied().unwrap_or_default()
            })
        }
    }

    /// A wall all along the east side of a square, full height.
    const EAST_WALL: [&str; 3] = ["..X ..X ..X", "..X ..X ..X", "..X ..X ..X"];

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn grid_mask_reads_rows_heights_and_columns() {
        let m = |rows: [&str; 3]| grid_mask(&rows.map(String::from));
        // NW bottom: row 0, group 0, column 0.
        assert_eq!(m(["X.. ... ...", "... ... ...", "... ... ..."]), 1);
        // SE top: row 2, group 2, column 2 -> 2*9 + 2*3 + 2.
        assert_eq!(m(["... ... ...", "... ... ...", "... ... ..X"]), 1 << 26);
        // Middle row, middle height, centre.
        assert_eq!(m(["... ... ...", "... .X. ...", "... ... ..."]), 1 << (9 + 3 + 1));
        assert_eq!(m(EAST_WALL).count_ones(), 9);
    }

    #[test]
    fn open_ground_gives_sight() {
        let w = World::new();
        assert_eq!(w.look([10, 10, 0], [20, 14, 0]), None);
        assert_eq!(w.look([10, 10, 0], [10, 10, 0]), None);
    }

    #[test]
    fn a_wall_between_blocks_at_its_side() {
        // Wall on the east side of (12, 10): the line along y = 10.5
        // meets it two thirds of the way across that square.
        let w = World::new().put([12, 10, 0], EAST_WALL, false);
        let hit = w.look([10, 10, 0], [15, 10, 0]).expect("blocked");
        assert!(close(hit, [12.0 + 2.0 / 3.0, 10.5, EYE]), "{hit:?}");
        // From the other side it is met at the same face.
        let hit = w.look([15, 10, 0], [10, 10, 0]).expect("blocked");
        assert!(close(hit, [13.0, 10.5, EYE]), "{hit:?}");
        // A line that passes beside it is not blocked.
        assert_eq!(w.look([10, 11, 0], [15, 11, 0]), None);
    }

    #[test]
    fn a_low_wall_does_not_block_at_eye_height() {
        let low = ["..X ... ...", "..X ... ...", "..X ... ..."];
        let w = World::new().put([12, 10, 0], low, false);
        assert_eq!(w.look([10, 10, 0], [15, 10, 0]), None);
    }

    #[test]
    fn walls_in_the_shooter_and_target_squares_do_not_block() {
        let w = World::new().put([10, 10, 0], EAST_WALL, false).put([15, 10, 0], EAST_WALL, false);
        assert_eq!(w.look([10, 10, 0], [15, 10, 0]), None);
    }

    #[test]
    fn a_floor_above_blocks_a_line_going_up() {
        // Target on level 2 at (14, 10); a roof (floor of level 1) over
        // squares 11–13 on row 10. The line rises from z 0.5 to 2.5 over
        // 4 squares, so it reaches z = 1 at x = 11.5: inside the roof.
        let mut w = World::new();
        for x in 11..=13 {
            w = w.floor([x, 10, 1]);
        }
        let hit = w.look([10, 10, 0], [14, 10, 2]).expect("blocked");
        assert!(close(hit, [11.5, 10.5, 1.0]), "{hit:?}");
        // With a transparent (or no) roof it gets through.
        assert_eq!(World::new().look([10, 10, 0], [14, 10, 2]), None);
    }

    #[test]
    fn a_floor_below_blocks_a_line_going_down() {
        // Looking down from level 2 through the floor of level 2.
        // The line drops from z 2.5 to 0.5 over 4 squares, so it reaches
        // z = 2 at x = 11.5, inside the floor of (11, 10, 2).
        let w = World::new().floor([11, 10, 2]);
        let hit = w.look([10, 10, 2], [14, 10, 0]).expect("blocked");
        assert!(close(hit, [11.5, 10.5, 2.0]), "{hit:?}");
    }

    #[test]
    fn diagonal_lines_find_a_corner_post() {
        // A post in the middle of (12, 12): the diagonal from (10, 10)
        // to (14, 14) runs straight through it.
        let post = ["... ... ...", "... .X. ...", "... ... ..."];
        let w = World::new().put([12, 12, 0], post, false);
        let hit = w.look([10, 10, 0], [14, 14, 0]).expect("blocked");
        assert!(close(hit, [12.0 + 1.0 / 3.0, 12.0 + 1.0 / 3.0, EYE]), "{hit:?}");
        // Shifted one square sideways it misses.
        assert_eq!(w.look([11, 10, 0], [15, 14, 0]), None);
    }

    #[test]
    fn to_screen_matches_the_square_centres() {
        let origin = [209, 322];
        for (x, y, l) in [(0, 0, 0), (40, 30, 2), (129, 99, 6)] {
            let c = crate::draw::square_centre(x, y, l, origin);
            let s = to_screen([x as f32 + 0.5, y as f32 + 0.5, l as f32], origin);
            assert_eq!(s, [c[0] as f32, c[1] as f32]);
        }
    }
}
