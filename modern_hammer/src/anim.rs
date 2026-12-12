//! Converted unit animation (`data/animation/anim_NNN.txt` + `.png`,
//! DESIGN.md §4.9): one file per animation group, with its sequences
//! (keys A/W/D/M and a frame range) and frames (place on the sheet and
//! drawing offset).
//!
//! The sheets can be far taller than a graphics card allows (up to
//! 91,910 px), so they are never loaded whole: `cut_frames` reads the PNG
//! row by row and stops after the last frame it needs.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::text::{self, LoadError, numbers};

/// Action numbers (the `A` key; `rules/animations.txt` order).
pub mod action {
    pub const ANIM: i32 = 1;
    pub const WALK: i32 = 2;
    pub const S_DEATH: i32 = 7;
    pub const STAND: i32 = 16;
    pub const S_READY: i32 = 17;
    pub const C_READY: i32 = 19;
    pub const C_DEATH: i32 = 28;
    pub const DEATH: i32 = 34;
}

/// One sequence: its 4 keys (A, W, D, M) and frames `first..=last`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub keys: [i32; 4],
    pub first: usize,
    pub last: usize,
}

impl Sequence {
    pub fn action(&self) -> i32 {
        self.keys[0]
    }
    pub fn facing(&self) -> i32 {
        self.keys[2]
    }
}

/// One frame: where it is on the sheet (x, y, w, h) and from the square's
/// anchor to its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub rect: [u32; 4],
    pub offset: [i32; 2],
}

#[derive(Debug, Clone)]
pub struct AnimGroup {
    pub id: u32,
    pub image: PathBuf,
    pub transparent: u8,
    pub sequences: Vec<Sequence>,
    pub frames: Vec<Frame>,
}

/// `data/animation/anim_NNN.txt` for a group.
pub fn group_path(anim_dir: &Path, id: u32) -> PathBuf {
    anim_dir.join(format!("anim_{id:03}.txt"))
}

impl AnimGroup {
    pub fn load(anim_dir: &Path, id: u32) -> Result<AnimGroup, LoadError> {
        let path = group_path(anim_dir, id);
        let f = text::read(&path)?;
        Self::from_file(&f, anim_dir, id)
    }

    pub fn from_file(f: &text::TextFile, anim_dir: &Path, id: u32) -> Result<AnimGroup, LoadError> {
        let p = &f.path;
        let image = anim_dir.join(&f.need_head("image")?.value);
        let t = f.need_head("transparent_index")?;
        let transparent = t
            .value
            .parse()
            .map_err(|_| LoadError::new(p, Some(t.line), "transparent_index is not 0-255"))?;
        let mut sequences = Vec::new();
        let mut frames = Vec::new();
        for b in &f.blocks {
            match b.kind.as_str() {
                "sequence" => {
                    let keys: Vec<i32> = b
                        .args
                        .iter()
                        .map(|a| a.parse())
                        .collect::<Result<_, _>>()
                        .ok()
                        .filter(|k: &Vec<i32>| k.len() == 4)
                        .ok_or_else(|| LoadError::new(p, Some(b.line), "a sequence needs 4 numbers"))?;
                    let fr: Vec<usize> = numbers(b.need("frames", p)?, 2, p)?;
                    sequences.push(Sequence { keys: [keys[0], keys[1], keys[2], keys[3]], first: fr[0], last: fr[1] });
                }
                "frame" => {
                    let n: usize = b.id().parse().map_err(|_| LoadError::new(p, Some(b.line), "bad frame number"))?;
                    if n != frames.len() {
                        return Err(LoadError::new(p, Some(b.line), format!("frame {n} out of order")));
                    }
                    let r: Vec<u32> = numbers(b.need("rect", p)?, 4, p)?;
                    let o: Vec<i32> = numbers(b.need("offset", p)?, 2, p)?;
                    frames.push(Frame { rect: [r[0], r[1], r[2], r[3]], offset: [o[0], o[1]] });
                }
                _ => {}
            }
        }
        for s in &sequences {
            if s.first > s.last || s.last >= frames.len() {
                return Err(LoadError::new(p, None, format!("sequence {:?} names frames past the end", s.keys)));
            }
        }
        Ok(AnimGroup { id, image, transparent, sequences, frames })
    }
}

/// RGBA pixels of one frame, `w * h * 4` bytes.
#[derive(Debug, Clone)]
pub struct FramePixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Cut the given frames out of the group's sheet. Reads rows only down to
/// the lowest of them. The sheet is an 8-bit palette PNG; `transparent`
/// becomes fully transparent.
pub fn cut_frames(group: &AnimGroup, wanted: &BTreeSet<usize>) -> Result<Vec<(usize, FramePixels)>, String> {
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let rects: Vec<(usize, [u32; 4])> = wanted.iter().map(|&n| (n, group.frames[n].rect)).collect();
    let bottom = rects.iter().map(|(_, r)| r[1] + r[3]).max().unwrap_or(0);
    let file = std::fs::File::open(&group.image).map_err(|e| format!("{}: {e}", group.image.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::IDENTITY);
    let mut reader = dec.read_info().map_err(|e| format!("{}: {e}", group.image.display()))?;
    let info = reader.info();
    if info.color_type != png::ColorType::Indexed || info.bit_depth != png::BitDepth::Eight {
        return Err(format!("{}: not an 8-bit palette PNG", group.image.display()));
    }
    let palette: Vec<u8> = info.palette.as_ref().map(|p| p.to_vec()).unwrap_or_default();
    let width = info.width;
    let mut out: Vec<(usize, FramePixels)> = rects
        .iter()
        .map(|&(n, r)| (n, FramePixels { width: r[2], height: r[3], rgba: vec![0; (r[2] * r[3] * 4) as usize] }))
        .collect();
    let mut y = 0u32;
    while y < bottom {
        let row = match reader.next_row().map_err(|e| format!("{}: {e}", group.image.display()))? {
            Some(r) => r,
            None => return Err(format!("{}: sheet ends before row {bottom}", group.image.display())),
        };
        let data = row.data();
        for ((_, r), (_, px)) in rects.iter().zip(out.iter_mut()) {
            if y < r[1] || y >= r[1] + r[3] || r[0] + r[2] > width {
                continue;
            }
            let fy = (y - r[1]) as usize;
            for fx in 0..r[2] as usize {
                let c = data[r[0] as usize + fx];
                if c == group.transparent {
                    continue;
                }
                let i = (fy * r[2] as usize + fx) * 4;
                let pi = c as usize * 3;
                let rgb = palette.get(pi..pi + 3).unwrap_or(&[255, 0, 255]);
                px.rgba[i..i + 3].copy_from_slice(rgb);
                px.rgba[i + 3] = 255;
            }
        }
        y += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sequences_and_frames() {
        let src = "# test\n\nimage = anim_007.png\ntransparent_index = 255\n\n[sequence 16 6 3 0]\naction = stand\nframes = 0 1\n\n[frame 0]\nrect = 0 0 4 5\noffset = 10 -2\n\n[frame 1]\nrect = 5 0 4 5\noffset = 11 -2\n";
        let f = text::parse(Path::new("anim_007.txt"), src.to_string()).unwrap();
        let g = AnimGroup::from_file(&f, Path::new("a"), 7).unwrap();
        assert_eq!(g.sequences, vec![Sequence { keys: [16, 6, 3, 0], first: 0, last: 1 }]);
        assert_eq!(g.frames[1], Frame { rect: [5, 0, 4, 5], offset: [11, -2] });
        assert_eq!(g.transparent, 255);
        assert_eq!(g.image, Path::new("a").join("anim_007.png"));
    }

    #[test]
    fn a_sequence_past_the_last_frame_is_an_error() {
        let src = "image = x.png\ntransparent_index = 0\n\n[sequence 1 0 1 0]\nframes = 0 3\n\n[frame 0]\nrect = 0 0 1 1\noffset = 0 0\n";
        let f = text::parse(Path::new("t.txt"), src.to_string()).unwrap();
        assert!(AnimGroup::from_file(&f, Path::new("."), 1).is_err());
    }
}
