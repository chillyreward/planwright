# Planwright

A design tool for interior designers: draw a floor plan in millimetres, walk through it in 3D, place parametric cabinets, and export plans, elevations, electrical layouts, cut lists and quotes. One Rust codebase runs as a desktop app and in the browser.

**Status: stage 0 of 8** (workspace, rules, empty plan canvas). The plan and its stages: [`docs/RUST-PLAN.md`](docs/RUST-PLAN.md). Rules for contributors and agents: [`AGENTS.md`](AGENTS.md).

## Run it

```sh
cargo run -p planwright                      # desktop
cd apps/planwright-web && trunk serve        # browser, at http://127.0.0.1:8080
cargo xtask ci                               # every check CI runs
```

Each push builds a Windows `planwright.exe` and the web version as downloadable artifacts in GitHub Actions.

The earlier Next.js plan is kept in [`archive/nextjs/`](archive/nextjs/) for reference.

Fonts: IBM Plex Sans and Mono, SIL Open Font License (`crates/pw-ui/assets/fonts/OFL-IBM-Plex.txt`).
