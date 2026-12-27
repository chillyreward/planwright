# Planwright: rules for anyone (human or agent) working in this repository

Read this file in full before any task. The build plan is [`docs/RUST-PLAN.md`](docs/RUST-PLAN.md); each stage has its own checkpoint. Do not build ahead of the current stage. "Planwright" is a placeholder name: it lives in one constant, `pw_ui::PRODUCT_NAME`.

## 1. Product

A design tool for **interior designers**, running in the browser (WebAssembly) and as a desktop app from one Rust codebase. A designer draws a floor plan in a precise 2D editor, walks through it in 3D, places parametric cabinets and furniture, and exports plans, elevations, electrical layouts, a cut list, a BOM and a quote. Stage 7 added helpers (plans from sketches and PDFs, layouts from descriptions, electrical suggestions, photo renders, MCP and Python): **a helper only ever proposes engine steps; the designer applies them as one undo step.** Reference products, for behaviour only: OPPEIN's design software, Coohom, 2020 Design. **Never copy their code, assets or wording.** Precision beats convenience: every value can be typed as an exact number.

## 2. Stack

- **Rust** (stable, edition 2024) for the whole product. **Python** only for the stage 7 AI service, through the Rust core's Python bindings. No C++ unless the plan is changed first.
- UI: **egui / eframe** with the **wgpu** renderer. Web: the same app compiled to `wasm32-unknown-unknown` with **Trunk** (WebGPU where available, WebGL2 otherwise).
- Serialization: `serde` + `serde_json`. Pin crate majors in the root `Cargo.toml`; upgrade a major only in its own change.

## 3. Crates and layers

| Layer | Crate | Job |
|---|---|---|
| 0 | `pw-geom` | Integer-mm points, f64 maths, polygons |
| 1 | `pw-doc` | The design document, file format, invariants, migrations |
| 2 | `pw-topology`, `pw-parametric` | Wall graph, rooms and wall outlines (`outline`); cabinets → parts |
| 3 | `pw-drawings`, `pw-mesh`, `pw-cutlist` | Drawings and exports; the 3D model, cameras, walkthrough collision and the CPU renderer; nesting, BOM, quote |
| 4 | `pw-engine` | `Session`, the command registry, undo, selection, snapping |
| 5 | `pw-ui`, `pw-mcp`, `pw-py` | egui front end; MCP server (`planwright-mcp`); Python bindings (outside the Cargo workspace: built with maturin, tested in CI's `python` job) |
| 6 | `planwright`, `planwright-web`, `planwright-cli` | Desktop app (control channel, installers via cargo-packager), web build (also the share-link viewer), CLI |

The AI service is Python in `services/ai` (FastAPI); it uses the engine only through `pw-py`, and returns engine steps, never documents.

`cargo xtask layers` enforces: a crate depends only on lower layers, and **nothing below layer 5 depends on egui, eframe, wgpu, winit or rfd**. A new crate is added to `LAYERS` in `xtask/src/main.rs` in the same change.

## 4. Rules

1. **Everything is a command.** Every action is a `CommandSpec` in `pw-engine` (stable id `group.verb`, label, params doc, `mutates`, JSON `run`). Panels, shortcuts, the CLI, MCP, scripts and AI call `Session::execute`. A UI panel never edits the document directly.
2. **A failed command changes nothing.** `Session::execute` restores the document on error; a successful mutating command is exactly one undo step.
3. **Never panic in shipped code.** `unwrap`, `expect`, `panic!`, `todo!` are denied outside tests; `unsafe` is forbidden. Bad input (a corrupt file, a wrong AI command) returns an error the user can read.
4. **Colours, sizes and fonts come from `pw_ui::theme`.** No colour literals in panels.
5. **Never present unfinished behaviour as working.** Disabled controls say which stage brings them.
6. **Casing:** file and folder names are lowercase snake_case (Rust) or kebab-case (crates); module paths must match on-disk casing exactly. The developer syncs through OneDrive on Windows, which once caused a path-casing bug.
7. **Accessibility:** text contrast ≥ 4.5:1, controls ≥ 3:1, every control reachable and usable by keyboard, every drawn surface named for screen readers (egui's AccessKit).
8. **Tests check behaviour** ("the point under the pointer stays put while zooming", "a refused change leaves the design untouched"), not constants. A bug fix adds a test that fails without it.
9. **No secrets** in code, logs or fixtures. Model keys live in the environment only (`services/ai/README.md`); cloud addresses and keys live in the services' settings (`docs/cloud-setup.md`). New dependencies need a permissive licence (MIT, Apache-2.0, BSD, Zlib, OFL for fonts); note anything else before adding it.
10. **Helpers propose, the designer decides.** AI, rules and agents return steps; they run through `batch.run` (one undo step) after the designer sees them. Sessions driven by agents or Python are confined to given folders (`Session::set_file_roots`).
11. **The database protects itself.** Schema changes are new numbered files in `supabase/migrations/`; every table has row-level security; shared designs are read only through `shared_design`. `supabase/tests/rls-scenarios.sql` covers each rule and runs in CI.

## 5. Units and coordinate system (never deviate)

- **All stored lengths are integer millimetres** (`pw_geom::Mm = i64`). Maths runs in `f64`; round to whole millimetres only when a change is committed, not during a live drag.
- **Plan space:** origin (0, 0), **+x right, +y down** (like SVG). Never flip y in stored data.
- **3D mapping:** world X = x / 1000, world Z = y / 1000, world Y (up) = height / 1000. 1 unit = 1 metre. Camera yaw uses the plan's angles: 0 looks along plan +x, 90° along plan +y.
- **3D lighting** lives in `pw_mesh::shade` and is copied exactly into `crates/pw-ui/src/view3d.wgsl`; change both together so CLI pictures and tests keep matching the app. The sun's shadow map is built once per model change on the CPU (`pw_mesh::ShadowMap`) and handed to the GPU as a packed RGBA8 image, so both renderers shade from the same map on every backend.
- **Textures:** a material may carry a picture (`texture: { image: data URL, size: [w, h] mm per tile }`); boards map it in the item's frame with the picture's width along the grain, floors in plan millimetres.
- Areas display in m² to 2 decimals; lengths in mm by default, with thin-space thousands (`12 450 mm`).
- Wall sides: for wall `a → b` with direction `d`, the normal is `n = (−d.y, d.x)`; sides are `positive` (+n) and `negative`. Never "left/right".

## 6. The design document (single source of truth)

One design is one JSON document (`.planwright` file, `pw_doc::DesignDocument`). Plan, 3D, drawings, cut lists and quotes are all **derived**; never store derived data (wall polygons, room polygons, areas).

```text
DesignDocument { schemaVersion: 5, units: "mm",
  meta { gridSize 100, defaultWallThickness 200, defaultWallHeight 2700 },
  vertices: { id → Vertex { id, x, y } },
  walls:    { id → Wall { id, a, b, thickness 50..600, height 1000..6000 } },
  openings: { id → Opening { id, wallId, kind door|window, offset (a → centre), width, height,
                             sillHeight, hinge a|b, swing positive|negative } },
  roomLabels: { id → RoomLabel { id, x, y, name, floor? } }   (outlines and areas are derived)
  items: { id → Item { id, type cabinet|worktop|furniture (+ its sizes and materials;
                      worktops: cutouts [{ kind sink|hob|other, x, y, width, depth }]),
                      mount: { on: "wall", wallId, side, offset (a → item start), elevation }
                           | { on: "floor", x, y, rotation } } },
  electrical: { id → ElectricalPoint { id, kind socket|doubleSocket|switch|cookerUnit|light|spotlight,
                      mount: wall { wallId, side, offset (centre), height } | ceiling { x, y },
                      circuit, controls: [light ids] (switches only) } },
  materials: { id → MaterialDef { id, name, usedFor board|worktop|floor|furniture, color "#RRGGBB",
                      texture?: { image: data URL, size: [w, h] mm per tile }, grain? } },
  production: { sheet [2440, 1220], kerf 4, trim 10, bandingAllowance 30, offcutMin [300, 100],
                sheets [{ material, thickness?, size }]  (boards sold in another size),
                prices { currency "KES", boards [{ material, thickness, perSheet }], banding / worktops
                         [{ material, perMetre, label? }], hardware { hinge, runnerPair, handle, shelfPin },
                         labour { perCabinet, perSheet }, worktopCutout, worktopJoint,
                         markupPercent, vatPercent },
                quote { client, reference, validDays 30, discountPercent, depositPercent, terms } }
                (schema 4 added prices, schema 5 board sizes, offcuts, labels, cut-outs and quote terms)
}   (built-in materials live in code; the document only stores the user's own)
```

IDs: a prefix and a number (`v12`, `w7`, `o3`, `r2`), from `pw_doc::next_id`, readable in scripts and agent output. Maps are ordered (`BTreeMap`) so files diff cleanly. Any schema change bumps `SCHEMA_VERSION` and adds a migration; a document from a newer build is refused, never half-read.

### Invariants (checked after every command from stage 1)

1. Every wall's `a` and `b` exist, and `a ≠ b`.
2. Wall length ≥ 100 mm.
3. No two walls join the same unordered vertex pair.
4. No orphaned vertices.
5. Every opening's wall exists, and it fits: `offset − width/2 ≥ 50` and `offset + width/2 ≤ length − 50`.
6. Openings on one wall do not overlap (touching is allowed).
7. `sillHeight + height ≤ wall.height`; doors have `sillHeight = 0`.
8. Walls never cross mid-span: a crossing becomes a shared vertex.
9. All coordinates and lengths are integers.
10. Items: sizes in range, materials exist, wall items fit on the wall `[0, length]`, stay below its height and never cover an opening. Worktop cut-outs (at most 6) are 20–1500 mm and leave 40 mm of worktop on every side and between each other.
11. Electrical points: the wall exists and the point fits on it; ceiling points are not checked against rooms.
12. Material ids are unique and colours parse.
13. A switch only controls lights that exist.
14. Production settings in range: sheet 300–6000 mm, kerf 0–10, trim 0–50, banding allowance 0–200; prices ≥ 0 and whole currency units; markup, VAT, discount and deposit 0–100 %; a three-letter currency; one price per board and thickness; one sheet size per board; offcuts kept from 50–3000 mm; a quote holds 0–365 days; short texts at most 80 characters, terms at most 1000.

After the invariants, `Session::execute` also refuses **clashes**: an item overlapping a wall or another item at the same height (`pw_topology::placement::clashes`). Two pieces of loose furniture may overlap.

Cabinet item frame: x along the width from its start, y from the back (wall) to the front, z up. Panels come from `pw_parametric::parts`: 18 mm boards, 6 mm back, 2 mm front gaps, 3 mm joints between fronts, drawer boxes for side-mount runners, and holes on the 32 mm system (shelf pins, hinge cups and plates). The cut list, nesting, bill of materials and quote (`pw-cutlist`) are derived from those parts, never stored; money is whole currency units, rounded half up per line.

## 7. Visual identity

For professional designers: the precision of Linear and the calm of a drafting table, not a generic SaaS look. Tokens in `pw_ui::theme::TOKENS`:

- Paper `#F7F5F0`; grid minor `#E4E0D6`, major `#D3CEC1` (every metre, coarser when zoomed out).
- Walls and ink: graphite `#2B2F33`. Selection and the single accent: signal orange (`#C44608` for text and strokes that need 4.5:1; never as a large fill).
- Chrome: quiet warm greys, 1 px borders, 4 px radius, compact density.
- Type: **IBM Plex Sans** for UI, **IBM Plex Mono** for every number and dimension (OFL, bundled in `crates/pw-drawings/assets/fonts`, used by the app and embedded in PDFs).

## 8. Definition of done (every change)

- `cargo xtask ci` passes (fmt, clippy with `-D warnings`, all tests, layers).
- `cargo xtask wasm` or the CI web job builds the browser version.
- Visual changes: screenshots of the desktop and web build checked against §7.
- Each stage ends with `docs/stage-N-report.md`: what was built, how the checkpoint was verified, known gaps.

## 9. Commands to know

`cargo run -p planwright` (desktop) · `cargo run -p planwright-cli -- run --script examples/two-bedroom-flat.json --export plan.svg` (headless) · `cargo run -p planwright-cli -- run --script examples/kitchen-flat.json --pdf set.pdf --dxf plan.dxf --gltf model.gltf` (drawing set and exports) · `cargo run -p planwright-cli -- commands` (every command and its parameters; stage 4–5 added `item.*`, `run.fill`, `worktop.fit`, `material.*`, `electrical.*`, `room.setFloor`, `export.elevation|pdf|dxf|gltf`; stage 6 added `production.set`, `price.*`, `quote.setTerms`, `worktop.*Cutout`, `cutlist.get`, `quote.get`, `export.cutlist|bom|quote|production`; stage 7 added `batch.run|preview`, `electrical.suggest`, `render.view|photo`) · `cargo run -p planwright-cli -- export design.planwright --production pack.pdf --cutlist parts.csv --quote quote.csv` · `cargo run -p planwright-cli -- render design.planwright --png photo.png --photo --samples 48` · `cargo run -p planwright -- --control 7341` (desktop app with the control channel) · `cargo run -p pw-mcp -- --open design.planwright --root ./designs` (MCP, headless) · `cd services/ai && planwright-ai` (assistant service; see its README) · `cd apps/planwright-web && trunk serve` (web, http://127.0.0.1:8080) · `bash supabase/tests/run-local.sh` (database rules on a local PostgreSQL) · `planwright --share <token>` (a link's read-only walkthrough on the desktop) · `cargo xtask ci` · `cargo xtask layers` · `cargo xtask wasm`
