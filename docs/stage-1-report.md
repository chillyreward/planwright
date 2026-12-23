# Stage 1 report: the core, without a screen

## What was built

- **`pw-geom`**: segment projection and intersection, collinear overlap, polygon area, centroid, point-in-polygon, a guaranteed-inside label point.
- **`pw-doc`**: schema 2 (adds `roomLabels`, migrated from schema 1 on open), sequential ids, the 9 invariants as `check()`, and `repair()` for damaged files.
- **`pw-topology`** (new, layer 2): walls join at shared corners. A new wall that crosses another splits both; a wall started on the middle of another makes a T; corners dropped on corners merge; deleting a divider rejoins the straight wall it split. Doors and windows stay in place through splits and joins. Rooms are found by walking the wall graph; floor areas use the inner faces (half of each wall's thickness), and stub walls are subtracted.
- **`pw-drawings`** (new, layer 3): the plan as shapes (walls with gaps, door leaves and swings, windows, room names and m², wall lengths) and SVG export at true millimetres. The stage 2 canvas paints the same shapes.
- **`pw-engine`**: every change is checked against the invariants and refused (with a sentence) if it breaks one; batches run many commands as one undo step; `preview` runs a command on a copy for live drags; snapping (corner, midpoint, perpendicular, on wall, angle steps, grid). 26 commands, listed by `planwright-cli commands`.
- **`planwright-cli`** (new): `run --script`, `exec`, `export`, `info`, `commands`.
- **`examples/two-bedroom-flat.json`**: an example flat built from 18 commands.

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| A JSON script builds a two-bedroom flat headless and exports a correct SVG plan | `cargo run -p planwright-cli -- run --script examples/two-bedroom-flat.json --export flat.svg` → 14 walls, 8 openings, 4 rooms. Areas checked by hand against inner faces (Bedroom 1 4.25 × 3.65 = 15.51 m², Bedroom 2 4.25 × 3.45 = 14.66 m², Bathroom 2.25 × 2.65 = 5.96 m², Living 5.45 × 4.45 + 3.10 × 2.75 = 32.78 m²) and locked in `crates/pw-engine/tests/two_bedroom_flat.rs`. The SVG is in `docs/img/` and built by CI as the `example-plan` artifact. |
| Property tests prove the 9 invariants after thousands of random edits | `random_edits_keep_every_invariant`: 96 runs of up to 60 random edits (walls, moves, deletes, doors, splits, lengths, undo, redo). After every edit the design passes `check()`, every refused edit leaves the design unchanged, and undoing everything returns an empty plan. |
| A corrupted file opens with a warning instead of crashing | `a_damaged_file_opens_repaired_with_warnings` (missing corner, orphan corner) and `a_damaged_file_is_an_error_not_a_crash` (not JSON, wrong types). The CLI prints each fix as `warning:`. |

`cargo xtask ci` passes (fmt, clippy `-D warnings`, 50 tests, layers).

## Known gaps

- A group of walls standing free inside a room (an island) is not subtracted from that room's area yet.
- Wall lengths in the SVG sit on one side of each wall and can overlap a door swing; proper dimension lines come with drawings in stage 5.
- Ids are numbered from the highest in use, so the id of the most recently deleted object can come back. Harmless today; stage 8 (shared editing) will switch to ids that never repeat.
