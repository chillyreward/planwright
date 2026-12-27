# Planwright: the Rust build plan

Replaces the Next.js plan (`prompts/01A`, `01B`), which is kept under `archive/nextjs/` for reference.
Status: **approved; stages 0–8 built** (stages 4–8 still need the hands-on checks listed in their reports; stage 8 needs the cloud set up, `docs/cloud-setup.md`) (reports in `docs/stage-N-report.md`). Each stage ends with a checkpoint that must pass before the next starts.

## 1. What we are building

A design tool for interior designers. A designer:

1. draws the floor plan of a built house in a precise 2D editor, every value in millimetres;
2. sees it in 3D and walks through it, generated from the same design document;
3. places parametric cabinets and furniture whose sizes can be typed;
4. exports plans, elevations, electrical layouts, a cut list, a bill of materials and a quote;
5. later, uses AI: floor plan from a photo or PDF, layout from text, photoreal renders, electrical suggestions.

Reference products for behaviour only: OPPEIN's design software, Coohom, 2020 Design. We never copy their code, assets or wording (the clean-room rule the Craft apps follow).

## 2. The architecture, taken from the Craft apps (CADCraft, VectorCraft, EffectCraft)

CADCraft is the closest working example of what we want: a pure-Rust CAD app with a floor-plan example, running natively and in the browser from one codebase. We copy its *shape*, not its code:

| Lesson from the Craft apps | What it means for Planwright |
|---|---|
| **Layered crates**, checked by a tool: nothing below the UI layer knows about egui or wgpu | Geometry, the document and the engine compile and test without a window. The same core runs in the app, the CLI, the MCP server, Python and the web |
| **Everything is a command**: every action has an id, JSON params, undo, and is listed in a registry | The 2D editor, keyboard shortcuts, scripts, the CLI, AI agents and the Python AI service all drive the design the same way. AI produces *commands*, never pixels or raw JSON |
| **Copy-on-write document**, undo is a cheap snapshot | Unlimited undo without memory blow-up; safe autosave |
| **One UI for desktop and web**: egui + wgpu natively, the same app compiled to WebAssembly | "Browser-based" is met by the WASM build; designers can also install a desktop app that works offline |
| **No panics, no `unsafe`**, input-size limits, `catch_unwind` around commands | A bad file or a bad AI command can never crash the editor or lose a design |
| **CLI + MCP + JSON control channel**, file access confined to given folders | Headless batch work (render all elevations, export every cut list) and safe agent control from day one |
| **Verification is part of the product**: a CPU renderer for tests, warnings returned from every import/export | Every stage has screenshots and numeric checks an agent can run without a GPU |

### Languages

- **Rust**: everything in the product. Geometry, document, engine, 2D editor, 3D renderer, drawings, cut-list optimiser, CLI, MCP server, WASM web build.
- **Python**: the AI service only (stage 7), using the same Rust core through Python bindings (PyO3 + maturin), so AI code calls `planwright.run("wall.add", {...})` instead of re-implementing geometry.
- **C++: not planned.** Two places it could become worth it, decided only when we reach them: a B-rep CAD kernel (OpenCASCADE) if clients need curved joinery or STEP export, and a production path tracer (Embree) if our Rust renderer is too slow for photoreal stills. Both would sit behind a Rust crate boundary.

### Crate layout (workspace `planwright/`)

| Layer | Crate | Job |
|---|---|---|
| L0 | `pw-geom` | Integer-mm points, f64 maths, segments, polygons, wall mitres, polygon booleans, triangulation |
| L1 | `pw-doc` | The design document: schema v1, versioned JSON (`.planwright`), invariants, copy-on-write stores, migrations |
| L2 | `pw-topology` | Wall graph: add/split/merge walls, junctions, room detection, openings on walls |
| L2 | `pw-mesh` | 3D meshes from the document: walls with door/window holes, floors, ceilings, skirting, cabinet parts |
| L2 | `pw-parametric` | Cabinet and furniture definitions → parts (panels, edges, holes) → meshes and cut-list rows |
| L3 | `pw-drawings` | Plan, elevations, electrical: display lists → SVG, PDF, DXF, PNG |
| L3 | `pw-cutlist` | Parts → sheet nesting (guillotine), BOM, quote in KES |
| L4 | `pw-engine` | `Session`, command registry, undo/redo, selection, snapping, autosave |
| L5 | `pw-ui` | egui front end: 2D canvas, 3D viewport (wgpu), panels, theme tokens, control channel |
| L5 | `pw-mcp` | MCP server over stdio, headless or bridged to the running app |
| L5 | `pw-py` | Python bindings (stage 7) |
| apps | `planwright`, `planwright-cli`, `planwright-web` | Desktop app, CLI, WASM build |
| tool | `xtask` | `ci`, `layers`, `wasm`, screenshots |

Units and axes stay as in the current `AGENTS.md`: **integer millimetres**, plan origin top-left, **+x right, +y down**; 3D world Y is up, 1 unit = 1 metre. The document schema (vertices, walls, openings, with `items` and `electrical` reserved) carries over unchanged, now as Rust types with serde.

## 3. Stages

Each stage ends with a checkpoint that must pass before the next starts. Nothing is built ahead of its stage.

### Stage 0: workspace and rules
Cargo workspace with the layers above, `xtask ci` (fmt, clippy with no-panic lints, tests, layer check, WASM build), GitHub Actions, `AGENTS.md` rewritten for Rust, an empty egui window natively and in the browser.
**Checkpoint:** `cargo xtask ci` green on Windows (your EliteBook) and in CI; the empty app opens as `planwright.exe` and at a local web URL.

### Stage 1: the core, without a screen
`pw-geom`, `pw-doc`, `pw-topology`, `pw-engine` with the first commands: `wall.add`, `wall.split`, `wall.move`, `wall.setThickness`, `opening.add`, `room.detect`, `undo`, `redo`, `file.save`, `file.open`. `planwright-cli run --script plan.json --export plan.svg`.
**Checkpoint:** a JSON script builds a two-bedroom flat headless and exports a correct SVG plan; property tests prove the 9 document invariants after thousands of random edits; a corrupted file opens with a warning instead of crashing.

### Stage 2: the 2D floor-plan editor
wgpu canvas with pan/zoom, walls by click or by typed length and angle, snapping (grid, endpoints, midpoints, perpendicular, angle steps), doors and windows dragged along walls, live dimensions you can click and type into, rooms with names and m² areas, selection and grips, undo, autosave, open/save. Every panel acts only through commands.
**Checkpoint:** draw a real client plan from a measured sketch in under 10 minutes; every length matches the typed value to the millimetre; 500 walls pan at 60 fps; the same build works in the browser.

### Stage 3: 3D view and walkthrough
`pw-mesh` (wall extrusion with mitred corners and opening holes, floors and ceilings from rooms), a wgpu renderer (physically based shading, one shadow-casting sun plus room lights, ambient occlusion later), orbit and first-person walk with wall collision, split view: edit in 2D, see 3D update.
**Checkpoint:** a 2D edit shows in 3D in the same frame for a 50-wall plan; walkthrough at 60 fps on the EliteBook's integrated graphics and in Chrome; the CLI renders a PNG of any camera for tests.

### Stage 4: catalogue, parametric cabinets, materials
A cabinet definition format (base, wall, tall, corner; carcass, doors, drawers, shelves, plinth) where every size is a parameter; placement that snaps to walls and fills runs; worktops; materials (board colours, worktops, floors) with textures you supply; furniture blocks.
**Checkpoint:** a kitchen of 12 units placed in 15 minutes; changing one cabinet's width re-flows the run; every part's size is exact to the millimetre.

### Stage 5: drawings and export
Plan, per-wall elevations and an electrical layer (sockets, switches, lights, circuits) as drawings with dimensions and title blocks; export to PDF, SVG and DXF; 3D export to glTF.
**Checkpoint:** a PDF set (plan, elevations, electrical) a carpenter and an electrician can work from; the DXF opens in a CAD program with layers intact.

### Stage 6: cut list, BOM and quote
Parts from every cabinet → cut list per board type with edge banding; sheet nesting on 2440 × 1220 mm boards with kerf and grain direction; BOM; quote in KES from your price list; CSV and PDF.
**Checkpoint:** cut list totals equal the sum of parts; nesting never overlaps parts or ignores grain; a quote reproduces by hand.

### Stage 7: automation and AI
MCP server and CLI completed; Python bindings; a Python FastAPI service for: floor plan from an image or PDF → wall commands; text → layout as commands the engine validates; photoreal renders (our own path tracer, or an image model guided by our depth and edge passes); electrical suggestions from rules you define. AI results arrive as an undoable batch with a preview, never silently.
**Checkpoint:** a photographed hand sketch becomes an editable plan that the designer only corrects; every AI change can be undone in one step.

### Stage 8: accounts, sharing and release
Projects in the cloud (Supabase), share a read-only walkthrough link with the client, version history, signed desktop installers, the web build on Vercel.
**Checkpoint:** a designer works on the desktop, the client opens the link on a phone and walks through the kitchen.

## 4. Risks to accept or decide now

- **Time.** Rust plus our own renderer is slower to first demo than Next.js with Three.js. In exchange we get the precision, speed and one-codebase desktop + web that the Next.js plan could not give. If the client needs a demo soon, say so: stage 3 can render with a simpler shader first.
- **Look.** egui looks like a professional tool, not a website. Your design system becomes theme tokens; I will push it as far as egui allows.
- **Agentic coding in Rust.** Antigravity writes Rust well when each prompt is narrow and the checkpoint is a command it can run. The stage prompts will be written that way.
- **Dependencies from storytold/craft-libs** (DXF, PDF, SVG writers) can save weeks. They are MIT OR Apache-2.0 like the Craft apps; I will confirm each crate's licence before using it.

## 5. Open questions for Lenny

1. Does the client need it **in the browser only**, or is a desktop app also fine? (It changes whether stage 0 ships both.)
2. Is there a **deadline or first demo date**?
3. Which **cabinet system**: 18 mm boards on the 32 mm system? Any standard sizes the client already uses?
4. **Local files first, cloud later** (stage 8), or must accounts and cloud saving be in the first version?
