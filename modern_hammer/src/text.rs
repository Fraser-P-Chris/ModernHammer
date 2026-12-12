//! Reader for our two-block text syntax (MAP_FORMAT.md §4).
//!
//! A file holds:
//! - `key = value` lines before the first block (file keys)
//! - record blocks: `[kind id ...]` followed by `key = value` lines
//! - grid blocks: `[grid name ...]` followed by rows of cells
//!
//! Lines starting with `#` are comments; blank lines are skipped. The
//! value is everything after `= `, exactly; `key =` alone is empty.
//! Every key, block and row remembers its line number, for error messages.

use std::fmt;
use std::path::{Path, PathBuf};

/// A problem found while loading: which file, which line, what is wrong.
#[derive(Debug, Clone)]
pub struct LoadError {
    pub file: PathBuf,
    pub line: Option<usize>,
    pub message: String,
}

impl LoadError {
    pub fn new(file: &Path, line: Option<usize>, message: impl Into<String>) -> Self {
        LoadError { file: file.to_path_buf(), line, message: message.into() }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(n) => write!(f, "{} line {}: {}", self.file.display(), n, self.message),
            None => write!(f, "{}: {}", self.file.display(), self.message),
        }
    }
}

impl std::error::Error for LoadError {}

/// One `key = value` line.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub key: String,
    pub value: String,
    pub line: usize,
}

/// One grid row, as written (cells separated by single spaces).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub text: String,
    pub line: usize,
}

impl Row {
    pub fn cells(&self) -> std::str::Split<'_, char> {
        self.text.split(' ')
    }
}

/// One `[kind args...]` block with its keys or grid rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: String,
    pub args: Vec<String>,
    pub line: usize,
    pub entries: Vec<Entry>,
    pub rows: Vec<Row>,
}

impl Block {
    /// The block's id: its words after the kind, joined by spaces.
    pub fn id(&self) -> String {
        self.args.join(" ")
    }

    /// The last value of `key`, if present.
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().rev().find(|e| e.key == key)
    }

    /// The value of a key that must be present.
    pub fn need(&self, key: &str, file: &Path) -> Result<&Entry, LoadError> {
        self.get(key).ok_or_else(|| {
            LoadError::new(
                file,
                Some(self.line),
                format!("[{} {}] has no `{}`", self.kind, self.id(), key),
            )
        })
    }
}

/// A whole parsed file. `source` is the text as read, kept so an
/// unchanged file can be written back exactly.
#[derive(Debug, Clone)]
pub struct TextFile {
    pub path: PathBuf,
    pub source: String,
    pub head: Vec<Entry>,
    pub blocks: Vec<Block>,
}

impl TextFile {
    pub fn head(&self, key: &str) -> Option<&Entry> {
        self.head.iter().rev().find(|e| e.key == key)
    }

    pub fn need_head(&self, key: &str) -> Result<&Entry, LoadError> {
        self.head(key)
            .ok_or_else(|| LoadError::new(&self.path, None, format!("no `{}` line", key)))
    }

    /// Check the `format = 1` line every file starts with.
    pub fn check_format(&self) -> Result<(), LoadError> {
        let e = self.need_head("format")?;
        if e.value != "1" {
            return Err(LoadError::new(
                &self.path,
                Some(e.line),
                format!("format {} is not supported (expected 1)", e.value),
            ));
        }
        Ok(())
    }
}

impl TextFile {
    /// The comment lines at the very top of the file (each with its `#`).
    pub fn header_comments(&self) -> Vec<String> {
        self.source
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .take_while(|l| l.starts_with('#'))
            .map(str::to_string)
            .collect()
    }

    /// Write the parsed contents back in our layout. For a file written by
    /// the converter this gives back its exact text (tested on all maps).
    /// Comments other than the header are not kept.
    pub fn rewrite(&self) -> String {
        let mut w = Writer::new(&self.header_comments());
        for e in &self.head {
            w.key(&e.key, &e.value);
        }
        for b in &self.blocks {
            let mut words = vec![b.kind.as_str()];
            words.extend(b.args.iter().map(String::as_str));
            w.block(&words.join(" "));
            for e in &b.entries {
                w.key(&e.key, &e.value);
            }
            for r in &b.rows {
                w.row(&r.text);
            }
        }
        w.finish()
    }
}

/// Writes our two-block syntax in the converter's layout
/// (tools/convert/blocks.py): header comments, a blank line, file keys,
/// then each block after a blank line. Lines end with `\n`.
pub struct Writer {
    out: String,
}

impl Writer {
    pub fn new(header: &[String]) -> Self {
        let mut out = String::new();
        for l in header {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
        Writer { out }
    }

    /// `key = value`, or `key =` for an empty value.
    pub fn key(&mut self, key: &str, value: &str) {
        debug_assert!(!value.contains('\n') && !value.contains('\r'));
        self.out.push_str(key);
        if value.is_empty() {
            self.out.push_str(" =\n");
        } else {
            self.out.push_str(" = ");
            self.out.push_str(value);
            self.out.push('\n');
        }
    }

    /// A block header: `words` is the kind and its arguments.
    pub fn block(&mut self, words: &str) {
        self.out.push_str("\n[");
        self.out.push_str(words);
        self.out.push_str("]\n");
    }

    /// One grid row.
    pub fn row(&mut self, text: &str) {
        self.out.push_str(text);
        self.out.push('\n');
    }

    pub fn finish(self) -> String {
        self.out
    }
}

/// Read and parse a file.
pub fn read(path: &Path) -> Result<TextFile, LoadError> {
    let bytes = std::fs::read(path).map_err(|e| LoadError::new(path, None, format!("cannot read: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|e| LoadError::new(path, None, format!("not UTF-8 text: {e}")))?;
    parse(path, text)
}

/// Parse text that came from `path` (the path is only used in messages).
pub fn parse(path: &Path, source: String) -> Result<TextFile, LoadError> {
    let mut head = Vec::new();
    let mut blocks: Vec<Block> = Vec::new();
    for (i, raw) in source.split('\n').enumerate() {
        let n = i + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if s.starts_with('[') && s.ends_with(']') {
            let mut words = s[1..s.len() - 1].split_whitespace().map(str::to_string);
            let kind = words
                .next()
                .ok_or_else(|| LoadError::new(path, Some(n), "empty block header `[]`"))?;
            blocks.push(Block { kind, args: words.collect(), line: n, entries: Vec::new(), rows: Vec::new() });
            continue;
        }
        if let Some(b) = blocks.last_mut().filter(|b| b.kind == "grid") {
            b.rows.push(Row { text: s.to_string(), line: n });
            continue;
        }
        let Some((k, v)) = line.trim_start().split_once('=') else {
            return Err(LoadError::new(path, Some(n), format!("line is not `key = value`: {s:?}")));
        };
        let entry = Entry {
            key: k.trim().to_string(),
            value: v.strip_prefix(' ').unwrap_or(v).to_string(),
            line: n,
        };
        match blocks.last_mut() {
            Some(b) => b.entries.push(entry),
            None => head.push(entry),
        }
    }
    Ok(TextFile { path: path.to_path_buf(), source, head, blocks })
}

/// Parse a value made of `count` whole numbers separated by spaces.
pub fn numbers<T: std::str::FromStr>(e: &Entry, count: usize, file: &Path) -> Result<Vec<T>, LoadError> {
    let parts: Vec<&str> = e.value.split_whitespace().collect();
    let bad = || {
        LoadError::new(
            file,
            Some(e.line),
            format!("`{}` must be {} whole number(s), found {:?}", e.key, count, e.value),
        )
    };
    if parts.len() != count {
        return Err(bad());
    }
    parts.iter().map(|p| p.parse::<T>().map_err(|_| bad())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys_blocks_and_grids() {
        let src = "# c\nformat = 1\n\n[unit u1]\nname = A b \npos = 1 2 3\nmessage =\n\n[grid level 0]\naa.... ......\n".to_string();
        let f = parse(Path::new("t.txt"), src).unwrap();
        assert_eq!(f.head("format").unwrap().value, "1");
        let u = &f.blocks[0];
        assert_eq!((u.kind.as_str(), u.id().as_str()), ("unit", "u1"));
        assert_eq!(u.get("name").unwrap().value, "A b ");
        assert_eq!(u.get("message").unwrap().value, "");
        assert_eq!(u.get("pos").unwrap().line, 6);
        let g = &f.blocks[1];
        assert_eq!(g.rows[0].cells().collect::<Vec<_>>(), vec!["aa....", "......"]);
        assert_eq!(g.rows[0].line, 10);
    }

    #[test]
    fn bad_line_reports_its_number() {
        let e = parse(Path::new("t.txt"), "format = 1\n[a b]\nnonsense\n".into()).unwrap_err();
        assert_eq!(e.line, Some(3));
    }
}
