//! A map's tileset: terrain types, tiles and the sheet images they use
//! (MAP_FORMAT.md §7 and §9). Loaded once per map, then read only.
//!
//! Sheet pictures are not decoded here: we only read each sheet's size
//! from its PNG header, to check the tiles' rectangles. The drawing part
//! loads every sheet once and all tiles share it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::text::{self, Block, LoadError};

/// What kind of picture a tile is. The order is the drawing order
/// within one square and level (EDITOR_SPEC §1.3d).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    Floor = 0,
    WallLeft = 1,
    WallRight = 2,
    Object = 3,
}

impl Layer {
    pub const ALL: [Layer; 4] = [Layer::Floor, Layer::WallLeft, Layer::WallRight, Layer::Object];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The name used in `tileset.txt` (`layer = ...`).
    pub fn name(self) -> &'static str {
        match self {
            Layer::Floor => "floor",
            Layer::WallLeft => "wall_left",
            Layer::WallRight => "wall_right",
            Layer::Object => "object",
        }
    }

    fn parse(s: &str) -> Option<Layer> {
        Layer::ALL.into_iter().find(|l| l.name() == s)
    }
}

/// A terrain type (`[type N]`), from the old `Defs.dat`.
#[derive(Debug, Clone)]
pub struct TerrainType {
    pub number: i32,
    pub flags: Vec<String>,
    pub move_cost: i32,
    pub protection: i32,
    pub visibility: i32,
    pub slope: String,
    /// The 27 small cells as written: 3 rows of "XXX ... ..." (X = blocked).
    pub blocks_move: Vec<String>,
    pub blocks_sight: Vec<String>,
}

/// One picture (`[tile NAME]`).
#[derive(Debug, Clone)]
pub struct Tile {
    pub name: String,
    pub layer: Layer,
    /// The 2-character code used in `terrain.txt` (floor and wall layers).
    pub code: Option<String>,
    /// Index into `Tileset::sheets`; `None` for `image = none`.
    pub sheet: Option<usize>,
    /// Where the picture sits on its sheet: x, y, width, height.
    pub rect: [u32; 4],
    /// From the square's anchor to the picture's top-left corner.
    pub offset: [i32; 2],
    pub terrain_type: i32,
    /// The next part of a multi-square object: tile index and dx, dy, dz.
    pub next_part: Option<(usize, [i32; 3])>,
    /// The picture shown when this one is damaged.
    pub damaged: Option<usize>,
    /// `damaged = frame N`: the original rule names a frame its bank does
    /// not have (254 in 399 tiles; MAP_FORMAT §7). Kept, never drawn.
    pub damaged_missing_frame: Option<u32>,
    /// Keys not used by the editor yet (`kind`, `destroy`, ...), kept as read.
    pub other: Vec<(String, String)>,
    pub line: usize,
}

/// One sheet image (`images/<bank>.png`).
#[derive(Debug, Clone)]
pub struct Sheet {
    /// As written in `tileset.txt`, relative to the tileset folder.
    pub path: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct Tileset {
    pub name: String,
    pub dir: PathBuf,
    pub title: String,
    pub transparent_index: u8,
    pub types: BTreeMap<i32, TerrainType>,
    pub tiles: Vec<Tile>,
    pub sheets: Vec<Sheet>,
    pub by_name: HashMap<String, usize>,
    /// (floor, wall_left, wall_right): code -> tile index.
    pub by_code: [HashMap<String, usize>; 3],
}

impl Tileset {
    pub fn tile(&self, index: usize) -> &Tile {
        &self.tiles[index]
    }

    /// Where a square's floor diamond sits relative to its anchor: the
    /// most common floor offset (209 322 in map 1, used by 115 of 246
    /// floor tiles). Used to find the square under the mouse.
    pub fn floor_origin(&self) -> [i32; 2] {
        let mut count: HashMap<[i32; 2], usize> = HashMap::new();
        for t in self.tiles.iter().filter(|t| t.layer == Layer::Floor) {
            *count.entry(t.offset).or_default() += 1;
        }
        count.into_iter().max_by_key(|&(o, n)| (n, o)).map(|(o, _)| o).unwrap_or([0, 0])
    }

    /// Load `<dir>/tileset.txt` and check every reference in it.
    pub fn load(dir: &Path, name: &str) -> Result<Tileset, LoadError> {
        let path = dir.join("tileset.txt");
        let file = text::read(&path)?;
        file.check_format()?;
        let title = file.head("title").map(|e| e.value.clone()).unwrap_or_default();
        let ti = file.need_head("transparent_index")?;
        let transparent_index = text::numbers::<u8>(ti, 1, &path)?[0];

        let mut ts = Tileset {
            name: name.to_string(),
            dir: dir.to_path_buf(),
            title,
            transparent_index,
            types: BTreeMap::new(),
            tiles: Vec::new(),
            sheets: Vec::new(),
            by_name: HashMap::new(),
            by_code: Default::default(),
        };
        let mut sheet_index: HashMap<String, usize> = HashMap::new();
        // Names of next_part / damaged, resolved once all tiles are known.
        let mut links: Vec<(usize, NextLink, DamagedLink)> = Vec::new();

        for b in &file.blocks {
            match b.kind.as_str() {
                "type" => ts.read_type(b, &path)?,
                "grid" => ts.read_type_grid(b, &path)?,
                "tile" => {
                    let (tile, next, damaged) = read_tile(b, &path, dir, &mut ts.sheets, &mut sheet_index)?;
                    if ts.by_name.contains_key(&tile.name) {
                        return Err(LoadError::new(&path, Some(b.line), format!("tile {} is defined twice", tile.name)));
                    }
                    let i = ts.tiles.len();
                    if let Some(code) = &tile.code {
                        if tile.layer == Layer::Object {
                            return Err(LoadError::new(&path, Some(b.line), "an object tile cannot have a `code`"));
                        }
                        let map = &mut ts.by_code[tile.layer.index()];
                        if let Some(&other) = map.get(code) {
                            return Err(LoadError::new(
                                &path,
                                Some(b.line),
                                format!("code {code} is already used by {} in layer {}", ts.tiles[other].name, tile.layer.name()),
                            ));
                        }
                        map.insert(code.clone(), i);
                    }
                    ts.by_name.insert(tile.name.clone(), i);
                    ts.tiles.push(tile);
                    links.push((i, next, damaged));
                }
                other => {
                    return Err(LoadError::new(&path, Some(b.line), format!("unknown block kind [{other}]")));
                }
            }
        }

        for (i, next, damaged) in links {
            if let Some((name, d, line)) = next {
                let t = ts.find(&name, &path, line, "next_part")?;
                ts.tiles[i].next_part = Some((t, d));
            }
            if let Some((name, line)) = damaged {
                let t = ts.find(&name, &path, line, "damaged")?;
                ts.tiles[i].damaged = Some(t);
            }
        }
        for t in &ts.tiles {
            if !ts.types.contains_key(&t.terrain_type) {
                return Err(LoadError::new(&path, Some(t.line), format!("tile {} uses type {}, which has no [type] block", t.name, t.terrain_type)));
            }
        }
        Ok(ts)
    }

    fn find(&self, name: &str, path: &Path, line: usize, key: &str) -> Result<usize, LoadError> {
        self.by_name
            .get(name)
            .copied()
            .ok_or_else(|| LoadError::new(path, Some(line), format!("`{key}` names tile {name}, which does not exist")))
    }

    fn read_type(&mut self, b: &Block, path: &Path) -> Result<(), LoadError> {
        let number = parse_one::<i32>(&b.id(), path, b.line, "type number")?;
        let int = |k: &str| -> Result<i32, LoadError> { Ok(text::numbers::<i32>(b.need(k, path)?, 1, path)?[0]) };
        let t = TerrainType {
            number,
            flags: b.need("flags", path)?.value.split_whitespace().map(str::to_string).collect(),
            move_cost: int("move_cost")?,
            protection: int("protection")?,
            visibility: int("visibility")?,
            slope: b.need("slope", path)?.value.clone(),
            blocks_move: Vec::new(),
            blocks_sight: Vec::new(),
        };
        if self.types.insert(number, t).is_some() {
            return Err(LoadError::new(path, Some(b.line), format!("type {number} is defined twice")));
        }
        Ok(())
    }

    fn read_type_grid(&mut self, b: &Block, path: &Path) -> Result<(), LoadError> {
        let (which, n) = match b.args.as_slice() {
            [w, n] => (w.as_str(), n),
            _ => return Err(LoadError::new(path, Some(b.line), "expected [grid blocks_move N] or [grid blocks_sight N]")),
        };
        let number = parse_one::<i32>(n, path, b.line, "type number")?;
        let rows: Vec<String> = b.rows.iter().map(|r| r.text.clone()).collect();
        if rows.len() != 3 || rows.iter().any(|r| r.len() != 11) {
            return Err(LoadError::new(path, Some(b.line), "a blocking grid has 3 rows like `XXX ... ...`"));
        }
        let t = self
            .types
            .get_mut(&number)
            .ok_or_else(|| LoadError::new(path, Some(b.line), format!("grid for type {number} before its [type] block")))?;
        match which {
            "blocks_move" => t.blocks_move = rows,
            "blocks_sight" => t.blocks_sight = rows,
            other => return Err(LoadError::new(path, Some(b.line), format!("unknown grid {other}"))),
        }
        Ok(())
    }
}

type NextLink = Option<(String, [i32; 3], usize)>;
type DamagedLink = Option<(String, usize)>;

fn read_tile(
    b: &Block,
    path: &Path,
    dir: &Path,
    sheets: &mut Vec<Sheet>,
    sheet_index: &mut HashMap<String, usize>,
) -> Result<(Tile, NextLink, DamagedLink), LoadError> {
    let name = b.id();
    let layer_e = b.need("layer", path)?;
    let layer = Layer::parse(&layer_e.value)
        .ok_or_else(|| LoadError::new(path, Some(layer_e.line), format!("unknown layer {}", layer_e.value)))?;
    let r = text::numbers::<u32>(b.need("rect", path)?, 4, path)?;
    let o = text::numbers::<i32>(b.need("offset", path)?, 2, path)?;
    let terrain_type = text::numbers::<i32>(b.need("type", path)?, 1, path)?[0];
    let image = b.need("image", path)?;
    let sheet = if image.value == "none" {
        None
    } else {
        let i = match sheet_index.get(&image.value) {
            Some(&i) => i,
            None => {
                let (width, height) = png_size(&dir.join(&image.value))
                    .map_err(|m| LoadError::new(path, Some(image.line), format!("sheet {}: {m}", image.value)))?;
                sheets.push(Sheet { path: image.value.clone(), width, height });
                sheet_index.insert(image.value.clone(), sheets.len() - 1);
                sheets.len() - 1
            }
        };
        let s = &sheets[i];
        if r[0] + r[2] > s.width || r[1] + r[3] > s.height {
            return Err(LoadError::new(
                path,
                Some(b.need("rect", path)?.line),
                format!("rect {} {} {} {} is outside sheet {} ({} x {})", r[0], r[1], r[2], r[3], s.path, s.width, s.height),
            ));
        }
        Some(i)
    };
    let next = match b.get("next_part") {
        None => None,
        Some(e) => {
            let parts: Vec<&str> = e.value.split_whitespace().collect();
            let bad = || LoadError::new(path, Some(e.line), "`next_part` must be: tile dx dy dz");
            if parts.len() != 4 {
                return Err(bad());
            }
            let mut d = [0i32; 3];
            for (k, p) in parts[1..].iter().enumerate() {
                d[k] = p.parse().map_err(|_| bad())?;
            }
            Some((parts[0].to_string(), d, e.line))
        }
    };
    let mut damaged_missing_frame = None;
    let damaged = match b.get("damaged") {
        None => None,
        Some(e) => match e.value.strip_prefix("frame ") {
            Some(n) => {
                damaged_missing_frame = Some(parse_one::<u32>(n, path, e.line, "frame number")?);
                None
            }
            None => Some((e.value.clone(), e.line)),
        },
    };
    const KNOWN: [&str; 8] = ["layer", "code", "image", "rect", "offset", "type", "next_part", "damaged"];
    let other = b
        .entries
        .iter()
        .filter(|e| !KNOWN.contains(&e.key.as_str()))
        .map(|e| (e.key.clone(), e.value.clone()))
        .collect();
    let tile = Tile {
        name,
        layer,
        code: b.get("code").map(|e| e.value.clone()),
        sheet,
        rect: [r[0], r[1], r[2], r[3]],
        offset: [o[0], o[1]],
        terrain_type,
        next_part: None,
        damaged: None,
        damaged_missing_frame,
        other,
        line: b.line,
    };
    Ok((tile, next, damaged))
}

fn parse_one<T: std::str::FromStr>(s: &str, path: &Path, line: usize, what: &str) -> Result<T, LoadError> {
    s.parse().map_err(|_| LoadError::new(path, Some(line), format!("bad {what}: {s:?}")))
}

/// Width and height from a PNG file's header, without decoding it.
pub fn png_size(path: &Path) -> Result<(u32, u32), String> {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|e| format!("cannot read: {e}"))?;
    if &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return Err("not a PNG file".into());
    }
    let w = u32::from_be_bytes(head[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(head[20..24].try_into().unwrap());
    Ok((w, h))
}
