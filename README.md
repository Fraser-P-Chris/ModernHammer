# ModernHammer

The shared core of the Hammer95 rebuild of Warhammer 40,000: Chaos Gate.
Two child repos depend on it:

- **hammer95** – research docs, converter and the map editor
- **HammerClient** – the game client

## What belongs here

Code that both the editor and the client need to read and understand maps
and rules: the text format, map state, tilesets, drawing order,
animations, units, mission records, line of sight, record fields, and
later the game rules.

### What is in it now (v0.1.0)

Moved from `hammer95/editor/src` on 2026-12-12, unchanged:

| Module | Holds |
|---|---|
| `text` | Our text file format: keys, blocks, grids, errors with file and line |
| `map` | A map folder: `map.txt`, terrain grid, objects, every other file as read, saving |
| `tileset` | Terrain types, tiles, sheet pictures (sizes only) |
| `draw` | Where each picture goes on screen and in what order; square under a screen point |
| `anim` | Converted unit animations |
| `units` | Units from `units.txt`, health bars, selection |
| `records` | Mission records and their pictures |
| `sight` | Line of sight (our own stand-in, unverified: hammer95 DESIGN.md §5) |
| `fields` | Record fields and their values |

Still in the editor: the editing code (undo, record forms, map check,
new characters, items, vehicles, triggers, objectives). It depends on
the modules above and can move later if the client needs it.

`cargo test` runs the modules' own tests and `tests/sample_map.rs`,
which loads the made-up sample map in `samples/` (copied from hammer95;
made by its `make_samples` tool, no game material). Checks on the 15
real maps need the private `data/` folder and stay in the editor.

**Rule: no Bevy here.** Core is plain Rust, so each child picks its own
Bevy version.

## How a child depends on it

In the child's `Cargo.toml`:

```toml
modern_hammer = { git = "https://github.com/Fraser-P-Chris/ModernHammer", tag = "v0.1.0" }
```

The repo is private, so Cargo has to use your own git login. Each child
has `.cargo/config.toml` with:

```toml
[net]
git-fetch-with-cli = true
```

## Working on core and a child at the same time

Check the repos out side by side:

```
~/ChaosGatePort/
  ModernHammer/
  hammer95/
  HammerClient/
```

Then create `~/ChaosGatePort/.cargo/config.toml` (outside every repo, so it
is never committed):

```toml
[patch."https://github.com/Fraser-P-Chris/ModernHammer"]
modern_hammer = { path = "ModernHammer/modern_hammer" }
```

Cargo now builds both children against your local ModernHammer. Delete or
rename that file to build against the tag again.

## Releasing a change

1. Commit and push ModernHammer, then tag it (`git tag v0.2.0 && git push --tags`).
2. In each child, change the `tag` in `Cargo.toml`, run `cargo update -p modern_hammer`, test, commit, push.

Before committing a child, check it builds without the local override, so
it doesn't depend on core changes that aren't pushed yet.
