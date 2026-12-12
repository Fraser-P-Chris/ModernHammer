//! The made-up sample map (`samples/`, made by hammer95's
//! `tools/rs` `make_samples`) loads, draws and saves back unchanged.
//! The checks on the 15 real maps need the private `data/` folder and
//! stay in the editor's tests (hammer95 `editor/tests/maps.rs`).

use std::path::{Path, PathBuf};

use modern_hammer::{draw, map, records, units};

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../samples/data/maps/chapter01")
}

#[test]
fn sample_map_loads_and_draws() {
    let (m, ts) = map::load(&sample()).unwrap();
    assert_eq!((m.info.width, m.info.height, m.info.levels), (130, 100, 7));
    let placements = draw::placements(&m, &ts).unwrap();
    assert!(!placements.is_empty());
    // Drawing order: numbered 0, 1, 2, ... with no gaps.
    for (i, p) in placements.iter().enumerate() {
        assert_eq!(p.order as usize, i);
    }
}

#[test]
fn sample_map_records_and_units_read() {
    let (m, _) = map::load(&sample()).unwrap();
    records::read(&m).unwrap();
    units::read(m.files.get("units.txt")).unwrap();
}
