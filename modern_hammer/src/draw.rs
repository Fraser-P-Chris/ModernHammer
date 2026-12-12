//! Where each picture goes and which covers which (EDITOR_SPEC §1.3c/§1.3d).
//! Pure data, no Bevy: the window code turns this list into sprites, and
//! the tests compare it with the converter's drawing check.

use crate::map::{MapState, TileRef};
use crate::text::LoadError;
use crate::tileset::{Layer, Tileset};

pub const HALF_W: i32 = 64;
pub const HALF_H: i32 = 32;
pub const LEVEL_H: i32 = 48;

/// Screen position of a square's anchor at zoom 1 (y grows downwards).
pub fn anchor(x: i32, y: i32, level: i32) -> [i32; 2] {
    [(x - y) * HALF_W - HALF_W, (x + y) * HALF_H - level * LEVEL_H - HALF_H]
}

/// The centre of a square's floor diamond on screen (y down), zoom 1.
/// `floor_origin` is `Tileset::floor_origin()`: from the anchor to the
/// top-left of the diamond's 128 × 64 box.
pub fn square_centre(x: i32, y: i32, level: i32, floor_origin: [i32; 2]) -> [i32; 2] {
    let a = anchor(x, y, level);
    [a[0] + floor_origin[0] + HALF_W, a[1] + floor_origin[1] + HALF_H]
}

/// Which square's floor diamond holds screen point (sx, sy) on `level`:
/// `square_centre` run backwards. The result may lie outside the map.
///
/// Going one square along x moves the centre (+64, +32) on screen, one
/// along y moves it (−64, +32). So u = dx / 64 = x − y and v = dy / 32 =
/// x + y, and the diamond of a square is exactly the area where both
/// (u + v) / 2 and (v − u) / 2 round to its x and y.
pub fn square_at(sx: f32, sy: f32, level: i32, floor_origin: [i32; 2]) -> [i32; 2] {
    let c = square_centre(0, 0, level, floor_origin);
    let u = (sx - c[0] as f32) / HALF_W as f32;
    let v = (sy - c[1] as f32) / HALF_H as f32;
    [((u + v) / 2.0).round() as i32, ((v - u) / 2.0).round() as i32]
}

/// The floor the mouse points at (A5): of the floors whose diamond holds
/// screen point (sx, sy) on levels 0 to `top`, the one drawn last, so the
/// one in front. `shown(x, y, level)` says whether that square has a
/// visible floor (it is also asked about squares off the map).
///
/// The same screen point lies on a square further back on each lower
/// level, so the key is the drawing order of `placements`: x + y, then x,
/// then level.
pub fn floor_at(
    sx: f32,
    sy: f32,
    top: i32,
    floor_origin: [i32; 2],
    mut shown: impl FnMut(i32, i32, i32) -> bool,
) -> Option<[i32; 3]> {
    let mut best: Option<((i32, i32, i32), [i32; 3])> = None;
    for level in 0..=top {
        let [x, y] = square_at(sx, sy, level, floor_origin);
        if shown(x, y, level) {
            let key = (x + y, x, level);
            if best.is_none_or(|(k, _)| key > k) {
                best = Some((key, [x, y, level]));
            }
        }
    }
    best.map(|(_, c)| c)
}

/// The outline of a flat floor diamond as a 128 × 64 picture (row by
/// row, true = line), for the grid (A7): `floor_outline` with no corner
/// raised, without the empty rows above.
pub fn diamond_outline() -> Vec<bool> {
    let skip = (LEVEL_H * 2 * HALF_W) as usize;
    floor_outline([false; 4]).split_off(skip)
}

/// Which corners of a sloped floor are one level (48 px) higher, in the
/// order left, top, right, bottom (as seen on screen). `slope` is the
/// terrain type's `slope` (`flat`, `n` … `nw`), `inverted` its `inverted`
/// flag.
///
/// Measured from the floor pictures (MODLOG 2026-12-11): `n` lifts the
/// bottom corner, `e` the left, `s` the top, `w` the right; the
/// in-between directions lift the two corners on either side (`ne` = left
/// and bottom). An inverted slope lifts every corner except the one the
/// opposite direction lifts (inverted `n` = all but the top).
pub fn raised_corners(slope: &str, inverted: bool) -> [bool; 4] {
    fn lifts(slope: &str) -> [bool; 4] {
        match slope {
            "n" => [false, false, false, true],
            "e" => [true, false, false, false],
            "s" => [false, true, false, false],
            "w" => [false, false, true, false],
            "ne" => [true, false, false, true],
            "se" => [true, true, false, false],
            "sw" => [false, true, true, false],
            "nw" => [false, false, true, true],
            _ => [false; 4],
        }
    }
    if !inverted {
        return lifts(slope);
    }
    let opposite = match slope {
        "n" => "s",
        "s" => "n",
        "e" => "w",
        "w" => "e",
        "ne" => "sw",
        "sw" => "ne",
        "se" => "nw",
        "nw" => "se",
        _ => return [false; 4],
    };
    lifts(opposite).map(|l| !l)
}

/// Height of a sloped floor's outline picture: the diamond plus one level.
pub const SLOPE_OUTLINE_H: i32 = 2 * HALF_H + LEVEL_H;

/// The outline of a floor (A7), as a 128 × `SLOPE_OUTLINE_H` picture
/// (row by row, true = line) whose bottom 64 rows hold the flat diamond's
/// place; `raised` comes from `raised_corners`, and raised corners sit one
/// level (48 px) higher.
///
/// A pixel is on the line when its centre lies inside the shape and a
/// neighbour's (left, right, up, down) does not, so the lines sit just
/// inside the edges between squares. The corners always sit at x = 0, 64,
/// 128, so the shape is, per column, everything between the top edge
/// (left → top → right corner) and the bottom edge (left → bottom →
/// right). The shape is taken half a pixel larger (the left and right
/// corners half a pixel out, top and bottom a quarter), so the tips reach
/// the picture's edge and neighbouring outlines meet without a gap.
pub fn floor_outline(raised: [bool; 4]) -> Vec<bool> {
    let (w, h) = (2 * HALF_W, SLOPE_OUTLINE_H);
    let y = |base: i32, up: bool| (base + LEVEL_H - if up { LEVEL_H } else { 0 }) as f32;
    let left = (-0.5, y(HALF_H, raised[0]));
    let top = (HALF_W as f32, y(0, raised[1]) - 0.25);
    let right = (2.0 * HALF_W as f32 + 0.5, y(HALF_H, raised[2]));
    let bottom = (HALF_W as f32, y(2 * HALF_H, raised[3]) + 0.25);
    let along = |a: (f32, f32), b: (f32, f32), x: f32| a.1 + (x - a.0) * (b.1 - a.1) / (b.0 - a.0);
    let inside = |px: i32, py: i32| {
        if !(0..w).contains(&px) || !(0..h).contains(&py) {
            return false;
        }
        let (x, yc) = (px as f32 + 0.5, py as f32 + 0.5);
        let (upper, lower) = if x <= HALF_W as f32 {
            (along(left, top, x), along(left, bottom, x))
        } else {
            (along(top, right, x), along(bottom, right, x))
        };
        upper.min(lower) <= yc && yc <= upper.max(lower)
    };
    let mut out = Vec::with_capacity((w * h) as usize);
    for py in 0..h {
        for px in 0..w {
            let edge = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| !inside(px + dx, py + dy));
            out.push(inside(px, py) && edge);
        }
    }
    out
}

/// One picture placed on the map.
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub square: [i32; 3],
    pub layer: Layer,
    pub tile: TileRef,
    pub sheet: usize,
    /// Picture's top-left corner on screen (y down), zoom 1.
    pub left: i32,
    pub top: i32,
    /// 0 = drawn first. Later pictures cover earlier ones.
    pub order: u32,
}

/// Every drawn picture of the whole map, in drawing order: squares further
/// back first (by x + y, then x), each square from level 0 up, and on each
/// level floor, left wall, right wall, object. Tiles with no picture
/// (`image = none`) are left out.
pub fn placements(map: &MapState, ts: &Tileset) -> Result<Vec<Placement>, LoadError> {
    placements_in(map, ts, [0, 0], [map.info.width as i32 - 1, map.info.height as i32 - 1])
}

/// Same, for the squares from `from` to `to` (both inclusive) only.
pub fn placements_in(map: &MapState, ts: &Tileset, from: [i32; 2], to: [i32; 2]) -> Result<Vec<Placement>, LoadError> {
    let objects = map.object_layer(ts)?;
    let mut squares: Vec<(i32, i32)> = Vec::new();
    for x in from[0]..=to[0] {
        for y in from[1]..=to[1] {
            squares.push((x, y));
        }
    }
    squares.sort_by_key(|&(x, y)| (x + y, x));
    let mut out = Vec::new();
    for (x, y) in squares {
        for level in 0..map.info.levels as i32 {
            let i = map.index(x, y, level).expect("square inside map");
            let t = map.terrain[i];
            let slots = [t[0], t[1], t[2], objects[i].map(|o| o.tile)];
            let a = anchor(x, y, level);
            for (layer, slot) in Layer::ALL.into_iter().zip(slots) {
                let Some(tile) = slot else { continue };
                let tt = ts.tile(tile as usize);
                let Some(sheet) = tt.sheet else { continue };
                out.push(Placement {
                    square: [x, y, level],
                    layer,
                    tile,
                    sheet,
                    left: a[0] + tt.offset[0],
                    top: a[1] + tt.offset[1],
                    order: out.len() as u32,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: [i32; 2] = [209, 322];

    #[test]
    fn every_square_centre_maps_back_to_its_square() {
        for level in 0..7 {
            for x in 0..130 {
                for y in 0..100 {
                    let c = square_centre(x, y, level, ORIGIN);
                    assert_eq!(square_at(c[0] as f32, c[1] as f32, level, ORIGIN), [x, y]);
                }
            }
        }
    }

    #[test]
    fn points_near_the_diamond_corners_stay_inside() {
        // 2 pixels in from each corner of square (40, 30) on level 2.
        let c = square_centre(40, 30, 2, ORIGIN).map(|v| v as f32);
        for (dx, dy) in [(0.0, -30.0), (62.0, 0.0), (0.0, 30.0), (-62.0, 0.0)] {
            assert_eq!(square_at(c[0] + dx, c[1] + dy, 2, ORIGIN), [40, 30], "offset {dx},{dy}");
        }
        // Just past each corner: the neighbour in that direction.
        assert_eq!(square_at(c[0], c[1] - 34.0, 2, ORIGIN), [39, 29]); // up: x-1, y-1
        assert_eq!(square_at(c[0] + 66.0, c[1], 2, ORIGIN), [41, 29]); // right: x+1, y-1
        assert_eq!(square_at(c[0], c[1] + 34.0, 2, ORIGIN), [41, 31]); // down: x+1, y+1
        assert_eq!(square_at(c[0] - 66.0, c[1], 2, ORIGIN), [39, 31]); // left: x-1, y+1
    }

    #[test]
    fn diamond_outline_is_a_closed_symmetric_line() {
        let o = diamond_outline();
        let (w, h) = (128usize, 64usize);
        let at = |x: usize, y: usize| o[y * w + x];
        for y in 0..h {
            let row: Vec<usize> = (0..w).filter(|&x| at(x, y)).collect();
            // Every row has line pixels at both ends, mirrored left/right.
            assert!(!row.is_empty(), "row {y}");
            for &x in &row {
                assert!(at(w - 1 - x, y), "row {y} not mirrored");
                assert!(at(x, h - 1 - y), "row {y} not mirrored top/bottom");
            }
        }
        // The middle of the diamond is empty; its left and right tips are line.
        assert!(!at(64, 32));
        assert!(at(0, 31) && at(127, 31));
    }

    #[test]
    fn sloped_outlines_reach_their_raised_corners() {
        let w = (2 * HALF_W) as usize;
        for (slope, inv) in [("n", false), ("e", false), ("s", false), ("w", false), ("ne", false), ("se", false), ("sw", false), ("nw", false), ("n", true), ("e", true), ("s", true), ("w", true)] {
            let r = raised_corners(slope, inv);
            let o = floor_outline(r);
            let at = |x: usize, y: i32| o[y as usize * w + x];
            let lift = |up: bool| if up { 0 } else { LEVEL_H };
            // Each corner's tip is on the line, at its own height: in one
            // of the two pixel rows that meet at the corner point.
            let tip = |x: usize, y: i32| at(x, y - 1) || at(x, y);
            assert!(tip(0, HALF_H + lift(r[0])), "{slope} {inv}: left");
            assert!(at(64, lift(r[1])), "{slope} {inv}: top");
            assert!(tip(127, HALF_H + lift(r[2])), "{slope} {inv}: right");
            assert!(at(64, 2 * HALF_H - 1 + lift(r[3])), "{slope} {inv}: bottom");
            // Nothing above the highest corner.
            let highest = if r.iter().any(|&u| u) { 0 } else { LEVEL_H };
            assert!(o[..highest as usize * w].iter().all(|&p| !p), "{slope} {inv}: above");
        }
        // Inverted n lifts all but the top; n lifts only the bottom.
        assert_eq!(raised_corners("n", true), [true, false, true, true]);
        assert_eq!(raised_corners("n", false), [false, false, false, true]);
        assert_eq!(raised_corners("flat", false), [false; 4]);
    }

    #[test]
    fn floor_at_picks_the_front_floor() {
        let c = square_centre(40, 30, 3, ORIGIN).map(|v| v as f32);
        // Floors everywhere: the highest shown level is in front.
        let [x6, y6] = square_at(c[0], c[1], 6, ORIGIN);
        assert_eq!(floor_at(c[0], c[1], 6, ORIGIN, |_, _, _| true), Some([x6, y6, 6]));
        // Only levels up to 3 shown: level 3, the square itself.
        assert_eq!(floor_at(c[0], c[1], 3, ORIGIN, |_, _, _| true), Some([40, 30, 3]));
        // A floor on level 3 only at (40, 30): found from above it too.
        assert_eq!(floor_at(c[0], c[1], 6, ORIGIN, |x, y, l| (x, y, l) == (40, 30, 3)), Some([40, 30, 3]));
        // Lower levels are further back: with floors on levels 0 and 1
        // only, level 1 wins, and its square is behind (40, 30).
        let [x1, y1] = square_at(c[0], c[1], 1, ORIGIN);
        assert!(x1 + y1 < 70);
        assert_eq!(floor_at(c[0], c[1], 6, ORIGIN, |_, _, l| l <= 1), Some([x1, y1, 1]));
        // No floor at all.
        assert_eq!(floor_at(c[0], c[1], 6, ORIGIN, |_, _, _| false), None);
    }
}
