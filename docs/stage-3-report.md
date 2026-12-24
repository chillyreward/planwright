# Stage 3 report: the 3D view and walkthrough

## What was built

- **`pw-mesh` (new crate, layer 3)**: the 3D model derived from the design, never stored.
  - Walls are extruded from the same outlines the plan fills, so mitred corners, T-junctions and free ends match the 2D view. Doors and windows cut holes with finished reveals (jambs, sill, head). A door as tall as its wall leaves no wall top over it.
  - Doors get a 40 mm leaf standing open the way the plan's swing arc shows, and the floor runs through the doorway. Windows get a 50 mm frame and glass.
  - Floors come from the room outlines; ceilings (walkthrough only) sit at the lowest wall height around each room.
  - Every face carries its own normal and winds counter-clockwise seen from that side, which the tests check.
- **Wall outlines moved down to `pw-topology::outline`**, so the plan drawing (`pw-drawings`) and the 3D model share one implementation. The plan output is unchanged; its tests still pass.
- **Cameras** (`pw_mesh::camera`): orbit (turn, pan, zoom, frame the model for the view's shape) and a walker at 1.6 m eye height. Yaw uses the plan's angles, so the walker's direction on the plan and in 3D always agree. The view and projection matrices are our own (depth 0–1 as wgpu expects) and are tested.
- **Walking into walls** (`pw_mesh::collide`): the walker is a 250 mm circle that slides along walls. Doors let you through; windows don't.
- **Lighting** (`pw_mesh::shade`): a calm sky-and-ground fill, one sun and a weak light along the look direction, lit from whichever side of a face you see. The GPU shader uses the same numbers.
- **CPU renderer** (`pw_mesh::raster`): depth buffer, near-plane clipping for walking, glass blended last, 2× supersampling. Tests use it to check pictures; the CLI uses it to render PNGs.
- **The 3D view in the editor** (`pw-ui/src/view3d.rs`, `view3d.wgsl`):
  - The bar at the top switches **Plan / Plan + 3D / 3D**; the choice is remembered between sessions.
  - Orbit: drag to turn, right-drag or Shift-drag to pan, scroll or pinch to zoom, F or double-click to frame.
  - **Walk through**: W A S D or arrows, Shift to hurry, drag to look, Esc to stop; "Go to room…" jumps to another room. While walking, the plan shows a marker where you stand and which way you look.
  - The model is rebuilt whenever the design's revision changes, so an edit in the plan shows in 3D in the same frame.
  - Drawn with wgpu into a 4× multisampled texture (depth buffer, glass blended after solids) and shown as an image. The shader writes sRGB-encoded colour itself into a plain 8-bit texture, so no platform's own sRGB handling is involved.
  - Picking a drawing tool while only the 3D view shows brings the plan back beside it. Undo and redo still work while the 3D view has keyboard focus.
- **CLI**: `--png out.png` on `run`, `exec`, `export`, and a new `render` command, with `--size`, `--yaw`/`--pitch` (orbit, framed) or `--walk x,y,yaw` (inside, ceilings on).

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| A 2D edit shows in 3D in the same frame (50-wall plan) | The scene is rebuilt from the session revision before drawing (`the_model_follows_every_change_to_the_design`). Timing for a much bigger plan: 312 walls, 132 doors, 144 rooms → 6 672 triangles. Rooms took 0.7 ms, the model 3.0 ms and walls-for-walking 2.1 ms (release build, `time_building_a_large_plan`). That is about 6 ms, and only on frames where the design changed. |
| Walkthrough at 60 fps on the EliteBook and in Chrome | **Works on both paths; frame rate still needs the EliteBook.** The desktop app runs correctly here on a software GL driver (llvmpipe), including walking with W A S D (screenshot below). The CI web build runs in Chrome through WebGL2 (screenshot below). Neither machine says anything about real frame rates. The example flat is about 520 triangles, drawn in one indexed draw call plus one for glass. |
| The CLI renders a PNG of any camera for tests | `planwright-cli render … --png` (orbit or `--walk`). Tests render with the same code and check pixels: the view from above is the right way round (plan right is image right, plan down is image down), and a walker facing a wall sees the wall. |

**Tests added (23):** wall, window and door surface areas exact to the square millimetre; faces point outward and wind correctly; floors and ceilings equal the room areas; picture orientation; walker sight line; render determinism; depth range; framing in wide and narrow views; pitch limits; sliding along walls; doors passable, walls not; sRGB round trip; two-sided lighting; walk start position; model rebuilt on edit and on switching to walking.

`cargo xtask ci` passes (fmt, clippy with `-D warnings`, all tests, layers). In GitHub Actions the Windows app and the web build also pass.

![Desktop: plan and 3D side by side, walking through the living room](img/editor-split.png)

![Web build in Chrome (WebGL2): plan and 3D side by side](img/web-split.png)

## Known gaps

- **No shadows yet.** The plan asked for a shadow-casting sun. Lighting is direction-only, so sunlight falls on surfaces a real sun would not reach (inside, with ceilings on). A shadow map is the next step for the 3D view. It belongs with stage 4's materials, where the look gets tuned anyway.
- **Room lights and ambient occlusion** are not in. Interiors read clearly, but they are flatter than a render.
- The walker always stands at 1.6 m; there is no crouch or eye-height setting yet.
- Glass is drawn in mesh order, not sorted by distance. Two panes seen through each other can blend in the wrong order (rare in a single-storey plan).
- The orbit camera re-frames itself when the view changes shape, until you first move it. After that it stays where you put it; Frame (or F) brings the whole model back.
