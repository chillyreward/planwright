# Stage 2 report: the 2D floor-plan editor

## What was built

- **Tools** (`pw-ui/src/editor.rs`): Select (V), Wall (W), Door (D), Window (N), Room name (R), Measure (M).
- **Walls by click or by number.** Click corner to corner; or type a length and press Enter (`3450`, `3 450`, `3.45m`, `345cm`), with an optional angle (`3450<90`, 0° = right, 90° = up). `x,y` + Enter starts a wall at an exact point. Clicking the first corner closes the room.
- **Snapping** (`pw-engine/src/snap.rs`): corner, midpoint, perpendicular foot, on wall, 15° angle steps, grid; a marker and guide line show which. Alt places freely; S or the Snap box turns it off.
- **Doors and windows**: placed with a live ghost showing width and distance from the wall end; dragged along their wall or onto another; distances to both wall ends shown while selected and editable in the panel; hinge end and swing side.
- **Live dimensions**: every wall shows its length; double-click a wall or click its length label to type a new one (`wall.setLength`).
- **Rooms**: found automatically when walls close; names typed on the plan or in the panel; floor area to the inside faces; the panel lists every room and the total.
- **Selection and grips**: hover highlight, selected outline, corner grips; drag a corner (merges when dropped on another, joins a wall in a T when dropped on it), drag a wall (its corners move with it), arrow-key nudges.
- **Drags preview the real command** on a copy (`Session::preview`) and run it once on release: one undo step, and a drag the engine would refuse shows the reason before it is dropped.
- **Properties panel** (`props.rs`): every value is a millimetre field that commits once on Enter or when focus leaves (Escape restores), so typing never creates a run of undo steps.
- **Files**: desktop Open / Save / Save as with real dialogs (`rfd`); browser Open with the file picker and Save as a download; Export plan as SVG on both. A damaged file opens repaired with the fixes listed.
- **Autosave** every 5 seconds and on exit (local storage in the browser, the app data folder on the desktop); the last design reopens with a note.
- **Drawing quality**: walls mitred at corners (no notches or seams), squared-off T-junctions, room captions only where they fit, wall lengths readable down to 1:125.

Everything in the panels and on the canvas runs engine commands; nothing edits the document directly.

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| Draw a real client plan from a measured sketch in under 10 minutes | Needs Lenny with a real sketch. Typed entry makes it a matter of reading lengths off the sketch: the 4-room example flat is 18 commands. |
| Every length matches the typed value to the millimetre | Typed lengths go straight into `wall.add` / `wall.setLength` as whole millimetres; `setting_a_length_moves_only_the_far_end` checks 3456 mm exactly; screenshots show 4 000 / 3 000 mm walls typed as `4000<0`, `3000<270`. |
| 500 walls pan at 60 fps | A 480-wall, 225-room grid builds, finds its rooms and exports in 40 ms (release). The plan is cached per change, so panning only repaints. Needs confirming on the EliteBook's own GPU; this workspace has only a software renderer. |
| The same build works in the browser | The CI web build, run in Chrome: walls typed, room found, Ctrl+S downloads the design, reload restores it from local storage, Ctrl+O opens the example flat through the file picker. |

`cargo xtask ci` passes; CI builds the web version and the Windows app.

## Known gaps

- Wall lengths sit on one side of each wall and can run into a door swing at some zooms; proper dimension strings come with drawings in stage 5.
- Selecting several things at once (box select, Shift-click) is not in yet.
- Opening a design asks before discarding unsaved changes only when the design has walls.
