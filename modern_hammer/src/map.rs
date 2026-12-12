//! The map state: what is saved (MAP_FORMAT.md §3–§6).
//!
//! Terrain (floor and the two walls) is a full grid per level. Objects are
//! a list; the squares their parts cover are worked out from the tileset
//! (`next_part`) by `object_layer`. Every other map file is kept as read,
//! so a save can write it back unchanged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::text::{self, LoadError, TextFile, Writer};
use crate::tileset::{Layer, Tileset};

/// Tile index into `Tileset::tiles`. Tilesets have at most ~3,000 tiles.
pub type TileRef = u16;

#[derive(Debug, Clone)]
pub struct MapInfo {
    pub name: String,
    pub tileset: String,
    pub width: usize,
    pub height: usize,
    pub levels: usize,
    /// First and last square of the play area (both inclusive).
    pub play_from: [i32; 2],
    pub play_to: [i32; 2],
}

/// One square's share of a placed object: which picture, which object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectPart {
    pub tile: TileRef,
    /// Index into `MapState::objects`.
    pub object: u32,
}

/// One placed scenery object (`[object oN]`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedObject {
    pub id: String,
    pub tile: TileRef,
    pub pos: [i32; 3],
    /// `expand = no`: only this square, do not follow `next_part`.
    pub expand: bool,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct MapState {
    pub dir: PathBuf,
    pub info: MapInfo,
    /// Floor, left wall, right wall for every square;
    /// index = (level * height + y) * width + x.
    pub terrain: Vec<[Option<TileRef>; 3]>,
    pub objects: Vec<PlacedObject>,
    /// Every file of the map folder as read (file name -> parsed file),
    /// including the ones the editor does not use yet.
    pub files: HashMap<String, TextFile>,
    /// Files whose blocks were changed by the editor (B6): saved with
    /// `TextFile::rewrite` instead of as read.
    pub edited: std::collections::BTreeSet<String>,
}

impl MapState {
    pub fn index(&self, x: i32, y: i32, level: i32) -> Option<usize> {
        let i = &self.info;
        if x < 0 || y < 0 || level < 0 || x as usize >= i.width || y as usize >= i.height || level as usize >= i.levels {
            return None;
        }
        Some((level as usize * i.height + y as usize) * i.width + x as usize)
    }

    /// Which object part stands on each square (same index as `terrain`).
    /// Fails if two parts land on one square or a part leaves the map.
    pub fn object_layer(&self, ts: &Tileset) -> Result<Vec<Option<ObjectPart>>, LoadError> {
        let path = self.dir.join("objects.txt");
        let mut layer: Vec<Option<ObjectPart>> = vec![None; self.terrain.len()];
        for (index, o) in self.objects.iter().enumerate() {
            let mut put = |p: [i32; 3], t: TileRef| -> Result<(), LoadError> {
                let i = self.index(p[0], p[1], p[2]).ok_or_else(|| {
                    LoadError::new(&path, Some(o.line), format!("object {}: part {} at {:?} is outside the map", o.id, ts.tile(t as usize).name, p))
                })?;
                if let Some(old) = layer[i] {
                    return Err(LoadError::new(
                        &path,
                        Some(o.line),
                        format!("object {}: square {:?} already holds {}", o.id, p, ts.tile(old.tile as usize).name),
                    ));
                }
                layer[i] = Some(ObjectPart { tile: t, object: index as u32 });
                Ok(())
            };
            put(o.pos, o.tile)?;
            if !o.expand {
                continue;
            }
            let (mut cur, mut p) = (o.tile as usize, o.pos);
            let mut steps = 0;
            while let Some((next, d)) = ts.tile(cur).next_part {
                p = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                if next == o.tile as usize && p == o.pos {
                    break;
                }
                put(p, next as TileRef)?;
                cur = next;
                steps += 1;
                if steps > 1000 {
                    return Err(LoadError::new(&path, Some(o.line), format!("object {}: parts never lead back to the first part", o.id)));
                }
            }
        }
        Ok(layer)
    }
}

/// What `MapState::save` did.
#[derive(Debug, Default)]
pub struct SaveReport {
    /// Files whose text changed and were written.
    pub written: Vec<String>,
    /// Files whose text on disk was already the same (left untouched).
    pub unchanged: Vec<String>,
}

impl MapState {
    /// The text of every file of the map folder, as it would be saved.
    /// `map.txt`, `terrain.txt` and `objects.txt` are written from the map
    /// state; the other files (not editable yet) exactly as they were read.
    pub fn texts(&self, ts: &Tileset) -> Vec<(String, String)> {
        let mut names: Vec<&String> = self.files.keys().collect();
        names.sort();
        names
            .into_iter()
            .map(|n| {
                let text = match n.as_str() {
                    "map.txt" => self.map_text(),
                    "terrain.txt" => self.terrain_text(ts),
                    "objects.txt" => self.objects_text(ts),
                    _ if self.edited.contains(n) => self.files[n].rewrite(),
                    _ => self.files[n].source.clone(),
                };
                (n.clone(), text)
            })
            .collect()
    }

    fn header(&self, file: &str) -> Vec<String> {
        self.files.get(file).map(|f| f.header_comments()).unwrap_or_default()
    }

    fn map_text(&self) -> String {
        let i = &self.info;
        let mut w = Writer::new(&self.header("map.txt"));
        w.key("format", "1");
        w.key("name", &i.name);
        w.key("tileset", &i.tileset);
        w.key("size", &format!("{} {} {}", i.width, i.height, i.levels));
        w.key("play_from", &format!("{} {}", i.play_from[0], i.play_from[1]));
        w.key("play_to", &format!("{} {}", i.play_to[0], i.play_to[1]));
        w.finish()
    }

    fn terrain_text(&self, ts: &Tileset) -> String {
        let (wd, h) = (self.info.width, self.info.height);
        let mut w = Writer::new(&self.header("terrain.txt"));
        w.key("format", "1");
        let mut row = String::with_capacity(wd * 7);
        for level in 0..self.info.levels {
            w.block(&format!("grid level {level}"));
            for y in 0..h {
                row.clear();
                for x in 0..wd {
                    if x > 0 {
                        row.push(' ');
                    }
                    for slot in self.terrain[(level * h + y) * wd + x] {
                        match slot {
                            Some(t) => row.push_str(ts.tile(t as usize).code.as_deref().expect("terrain tiles have a code")),
                            None => row.push_str(".."),
                        }
                    }
                }
                w.row(&row);
            }
        }
        w.finish()
    }

    fn objects_text(&self, ts: &Tileset) -> String {
        let mut w = Writer::new(&self.header("objects.txt"));
        w.key("format", "1");
        for o in &self.objects {
            w.block(&format!("object {}", o.id));
            w.key("tile", &ts.tile(o.tile as usize).name);
            w.key("pos", &format!("{} {} {}", o.pos[0], o.pos[1], o.pos[2]));
            if !o.expand {
                w.key("expand", "no");
            }
        }
        w.finish()
    }

    /// Save every file of the map folder (A6). A file is only written if
    /// its text differs from what is on disk; it is first written to
    /// `<name>.saving` and then renamed over the old file, so a failed save
    /// never leaves half a file.
    pub fn save(&self, ts: &Tileset) -> std::io::Result<SaveReport> {
        let mut report = SaveReport::default();
        for (name, text) in self.texts(ts) {
            let path = self.dir.join(&name);
            if std::fs::read(&path).ok().as_deref() == Some(text.as_bytes()) {
                report.unchanged.push(name);
                continue;
            }
            let tmp = self.dir.join(format!("{name}.saving"));
            std::fs::write(&tmp, text.as_bytes())?;
            std::fs::rename(&tmp, &path)?;
            report.written.push(name);
        }
        Ok(report)
    }
}

/// What a Save As folder holds (B4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAsTarget {
    /// An empty folder: nothing is written over.
    Empty,
    /// A folder that already holds a map (`map.txt`): ask before writing over it.
    ExistingMap,
}

/// Whether a map with tileset `tileset` can be saved into `dir` with Save
/// As (B4): the folder must be empty or hold a map, and the tileset must be
/// found from there (`<dir>/../../tilesets/<tileset>`, as `load` looks for
/// it), so the saved map opens again. The reason if not.
pub fn save_as_target(dir: &Path, tileset: &str) -> Result<SaveAsTarget, String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    let ts_dir = dir.join("..").join("..").join("tilesets").join(tileset);
    if !ts_dir.is_dir() {
        return Err(format!(
            "The map could not be opened again from {}: its tileset folder {} is not there. \
             Save it in a folder inside data\\maps.",
            dir.display(),
            ts_dir.display()
        ));
    }
    let mut entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    if dir.join("map.txt").is_file() {
        Ok(SaveAsTarget::ExistingMap)
    } else if entries.next().is_none() {
        Ok(SaveAsTarget::Empty)
    } else {
        Err(format!("{} is not empty and holds no map. Choose an empty folder or a map folder.", dir.display()))
    }
}

impl MapState {
    /// Save every file into another folder (Save As, B4) and work on that
    /// folder from now on. Check the folder with `save_as_target` first. On
    /// failure the map keeps its old folder.
    pub fn save_to(&mut self, ts: &Tileset, dir: &Path) -> std::io::Result<SaveReport> {
        let old = std::mem::replace(&mut self.dir, dir.to_path_buf());
        let r = self.save(ts);
        if r.is_err() {
            self.dir = old;
        }
        r
    }
}

/// Load a map folder (`data/maps/chapterNN`) and its tileset.
pub fn load(dir: &Path) -> Result<(MapState, Tileset), LoadError> {
    if !dir.is_dir() {
        return Err(LoadError::new(dir, None, "map folder not found"));
    }
    let map_path = dir.join("map.txt");
    let map_file = text::read(&map_path)?;
    map_file.check_format()?;
    let info = read_info(&map_file)?;

    // MAP_FORMAT §3: data/maps/<map>/ and data/tilesets/<tileset>/.
    let ts_dir = dir.join("..").join("..").join("tilesets").join(&info.tileset);
    if !ts_dir.is_dir() {
        let line = map_file.head("tileset").map(|e| e.line);
        return Err(LoadError::new(&map_path, line, format!("tileset folder {} not found", ts_dir.display())));
    }
    let tileset = Tileset::load(&ts_dir, &info.tileset)?;

    let mut files = HashMap::new();
    files.insert("map.txt".to_string(), map_file);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| LoadError::new(dir, None, format!("cannot list folder: {e}")))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".txt") && n != "map.txt")
        .collect();
    names.sort();
    for n in names {
        let f = text::read(&dir.join(&n))?;
        files.insert(n, f);
    }

    let terrain = read_terrain(files.get("terrain.txt"), &dir.join("terrain.txt"), &info, &tileset)?;
    let objects = read_objects(files.get("objects.txt"), &dir.join("objects.txt"), &tileset)?;
    let map = MapState { dir: dir.to_path_buf(), info, terrain, objects, files, edited: Default::default() };
    map.object_layer(&tileset)?; // check now, so errors show at load time
    Ok((map, tileset))
}

fn read_info(f: &TextFile) -> Result<MapInfo, LoadError> {
    let p = &f.path;
    let size = text::numbers::<usize>(f.need_head("size")?, 3, p)?;
    let from = text::numbers::<i32>(f.need_head("play_from")?, 2, p)?;
    let to = text::numbers::<i32>(f.need_head("play_to")?, 2, p)?;
    Ok(MapInfo {
        name: f.need_head("name")?.value.clone(),
        tileset: f.need_head("tileset")?.value.clone(),
        width: size[0],
        height: size[1],
        levels: size[2],
        play_from: [from[0], from[1]],
        play_to: [to[0], to[1]],
    })
}

fn read_terrain(
    f: Option<&TextFile>,
    path: &Path,
    info: &MapInfo,
    ts: &Tileset,
) -> Result<Vec<[Option<TileRef>; 3]>, LoadError> {
    let f = f.ok_or_else(|| LoadError::new(path, None, "file not found"))?;
    f.check_format()?;
    let (w, h, l) = (info.width, info.height, info.levels);
    let mut terrain = vec![[None; 3]; w * h * l];
    let mut seen = vec![false; l];
    for b in &f.blocks {
        let level = match (b.kind.as_str(), b.args.as_slice()) {
            ("grid", [a, n]) if a == "level" => n.parse::<usize>().ok().filter(|&n| n < l),
            _ => None,
        }
        .ok_or_else(|| LoadError::new(path, Some(b.line), format!("expected [grid level 0] … [grid level {}]", l - 1)))?;
        if seen[level] {
            return Err(LoadError::new(path, Some(b.line), format!("level {level} appears twice")));
        }
        seen[level] = true;
        if b.rows.len() != h {
            return Err(LoadError::new(path, Some(b.line), format!("level {level} has {} rows, expected {h}", b.rows.len())));
        }
        for (y, row) in b.rows.iter().enumerate() {
            let mut x = 0;
            for cell in row.cells() {
                if x >= w {
                    return Err(LoadError::new(path, Some(row.line), format!("row has more than {w} cells")));
                }
                if cell.len() != 6 || !cell.is_ascii() {
                    return Err(LoadError::new(path, Some(row.line), format!("cell {} (x = {x}) is {cell:?}; a cell is 6 characters", x + 1)));
                }
                let slot = &mut terrain[(level * h + y) * w + x];
                for (s, layer) in [Layer::Floor, Layer::WallLeft, Layer::WallRight].into_iter().enumerate() {
                    let code = &cell[2 * s..2 * s + 2];
                    if code == ".." {
                        continue;
                    }
                    let t = ts.by_code[s].get(code).ok_or_else(|| {
                        LoadError::new(
                            path,
                            Some(row.line),
                            format!("x = {x}: code {code:?} is not a {} in tileset {}", layer.name(), ts.name),
                        )
                    })?;
                    slot[s] = Some(*t as TileRef);
                }
                x += 1;
            }
            if x != w {
                return Err(LoadError::new(path, Some(row.line), format!("row has {x} cells, expected {w}")));
            }
        }
    }
    if let Some(missing) = seen.iter().position(|s| !s) {
        return Err(LoadError::new(path, None, format!("no grid for level {missing}")));
    }
    Ok(terrain)
}

fn read_objects(f: Option<&TextFile>, path: &Path, ts: &Tileset) -> Result<Vec<PlacedObject>, LoadError> {
    let f = f.ok_or_else(|| LoadError::new(path, None, "file not found"))?;
    f.check_format()?;
    let mut out = Vec::with_capacity(f.blocks.len());
    for b in &f.blocks {
        if b.kind != "object" {
            return Err(LoadError::new(path, Some(b.line), format!("unexpected block [{}]", b.kind)));
        }
        let te = b.need("tile", path)?;
        let tile = *ts
            .by_name
            .get(&te.value)
            .ok_or_else(|| LoadError::new(path, Some(te.line), format!("tile {} is not in tileset {}", te.value, ts.name)))?;
        if ts.tile(tile).layer != Layer::Object {
            return Err(LoadError::new(path, Some(te.line), format!("tile {} is not an object", te.value)));
        }
        let pos = text::numbers::<i32>(b.need("pos", path)?, 3, path)?;
        let expand = match b.get("expand") {
            None => true,
            Some(e) if e.value == "no" => false,
            Some(e) if e.value == "yes" => true,
            Some(e) => return Err(LoadError::new(path, Some(e.line), "`expand` must be yes or no")),
        };
        out.push(PlacedObject { id: b.id(), tile: tile as TileRef, pos: [pos[0], pos[1], pos[2]], expand, line: b.line });
    }
    Ok(out)
}
