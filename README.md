# Planwright

A design tool for interior designers: draw a floor plan in millimetres, walk through it in 3D, place parametric cabinets, and export plans, elevations, electrical layouts, cut lists and quotes. One Rust codebase runs as a desktop app and in the browser.

**Status: stage 2 of 8**: the 2D floor-plan editor works on the desktop and in the browser (walls by click or typed length, snapping, doors and windows, rooms with names and areas, undo, autosave, open, save and SVG export). Stage 3 adds the 3D view. The plan and its stages: [`docs/RUST-PLAN.md`](docs/RUST-PLAN.md). Rules for contributors and agents: [`AGENTS.md`](AGENTS.md).

## Run it

```sh
cargo run -p planwright                      # desktop
cd apps/planwright-web && trunk serve        # browser, at http://127.0.0.1:8080
cargo xtask ci                               # every check CI runs

# headless: build the example flat from a script and export the plan
cargo run -p planwright-cli -- run --script examples/two-bedroom-flat.json --save flat.planwright --export flat.svg
cargo run -p planwright-cli -- commands      # every command and its parameters
```

![The editor with the example two-bedroom flat open](docs/img/editor.png)

### Drawing a plan

| Key | Tool |
|---|---|
| V | Select: drag corners, walls, doors and windows; arrow keys nudge 10 mm (Shift: one grid step); Delete removes |
| W | Wall: click corner to corner, or type a length and press Enter (`3450`, `3.45m`, `3450<90` for an angle); double-click or Esc finishes |
| D / N | Door / window: click on a wall; the side you click is the side a door opens to |
| R | Room: click inside a room to name it |
| M | Measure: click two points |

Snapping finds corners, midpoints, walls, perpendiculars, 15° steps and the grid; hold Alt to place freely, S turns it off. Double-click a wall (or click its length label) to type an exact length. The design is kept between sessions automatically; File saves a copy (a download in the browser).

Each push builds a Windows `planwright.exe` and the web version as downloadable artifacts in GitHub Actions.

The earlier Next.js plan is kept in [`archive/nextjs/`](archive/nextjs/) for reference.

Fonts: IBM Plex Sans and Mono, SIL Open Font License (`crates/pw-ui/assets/fonts/OFL-IBM-Plex.txt`).
