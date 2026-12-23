# Stage 0 report: workspace and rules

## Built

- Cargo workspace (Rust 2024) with the layered crates the plan needs now: `pw-geom` (L0), `pw-doc` (L1), `pw-engine` (L4), `pw-ui` (L5), and the apps `planwright` (desktop) and `planwright-web` (WebAssembly). Later crates are already reserved in the layer table.
- `pw-doc`: the design document schema v1 as Rust types, `.planwright` JSON with stable key order, refusal of files from a newer build, errors instead of crashes on bad input.
- `pw-engine`: `Session` with the command registry, undo and redo, "did you mean" for misspelt ids, and the rule that a failed command leaves the design untouched. First commands: `doc.info`, `doc.setGrid`, `undo`, `redo`.
- `pw-ui`: the window layout (menu bar, tool rail, plan canvas, properties, status bar), the theme tokens from AGENTS.md §7 with IBM Plex Sans and Mono, and a plan canvas with pan (middle/right drag or Space + drag), zoom about the pointer (wheel or pinch), fit (F), an adaptive grid (minor = grid size, major every metre or coarser), the origin marker, a scale bar, and the cursor position in millimetres. The grid size field already goes through the `doc.setGrid` command, with undo.
- `cargo xtask ci` (fmt, clippy `-D warnings`, tests, layer rule) and `cargo xtask layers`, `cargo xtask wasm`.
- GitHub Actions: checks on Linux, the web build with Trunk, and a release `planwright.exe` for Windows, each uploaded as an artifact.
- Vercel project `planwright` building the web version from `scripts/vercel-build.sh`.
- AGENTS.md rewritten for Rust; the Next.js plan moved to `archive/nextjs/`.

## Checkpoint

| Check | Result |
|---|---|
| `cargo xtask ci` locally | passes (12 tests, layers ok) |
| CI: checks on Linux | passes |
| CI: web build with Trunk | passes |
| CI: Windows build | see the run for this commit |
| Desktop app opens on Lenny's EliteBook | to be confirmed by Lenny |
| Web app opens in a browser | checked on the Vercel preview |

## Known gaps

- Tools are visible but disabled until stage 2; File menu items until stage 1.
- The cloud workspace that builds this has no wasm32 target or GPU, so web and Windows builds are verified in CI and on Vercel, and the desktop window on Lenny's laptop.
