# Stage 4 report: catalogue, parametric cabinets, materials

## What was built

- **Schema 3** (`pw-doc`): `items`, `electrical` and `materials` are now maps like walls and openings; a room label can carry a floor material. Version 2 files open through `migrate_v2_to_v3` (empty arrays become empty maps). Ids for the new things come from `next_id` (`i7`, `e3`, `m1`).
- **Items** (`pw_doc::items`): cabinets (base, wall, tall, corner, filler), worktops and furniture blocks (sofa, bed, table, chair, desk, wardrobe, plain block). An item hangs on a wall side (`offset` from end a to the item's start, `elevation` off the floor) or stands on the floor (`x`, `y`, `rotation`). Every size is a field; `Cabinet::standard` gives the usual starting sizes (base 720 carcass on a 150 plinth, 560 deep; wall 720 × 320 at 1450; tall 2100).
- **Materials**: 19 built-ins (boards, worktops, floors, furniture) live in code; the design stores only the user's own (`material.add`, a name, what it is for and a colour). Rooms get a floor finish with `room.setFloor`.
- **Invariants 10–13** and **clashes**: items must fit on their wall, stay under its height and never cover a door or window; an item may not overlap a wall or another item at the same height (`pw_topology::placement::clashes`, separating-axis test). A refused placement changes nothing, like every other command.
- **`pw-parametric` (new crate, layer 2)**: `parts(item)` turns an item into its panels, each with its name, material, size along the grain × across × thickness, edges to band, and the box it occupies. Construction: back behind the sides; sides `depth − back`; bottom between the sides; front and back rails on base and corner units, a top panel on wall and tall units; shelves set back 20 mm; plinth set back 50 mm; fronts with 2 mm gaps and 3 mm joints; a corner unit gets a blind panel and its door hinges away from the blind. Drawer boxes are not listed (they are bought as runner systems; the panel says so).
- **Engine commands**: `item.add | update | move | delete | list | parts`; `run.fill` (fills a free stretch of wall with the fewest standard widths from 800/600/500/450/400/300, choosing by dynamic programming, and a filler for any remainder); `worktop.fit` (one top along a run of base units, its ends clipped where another top already sits, so tops butt at corners); `material.list | add | update | delete`; `room.setFloor`. Changing a cabinet's width with `item.update` re-flows the run: the units that come after it on the same wall side move along so they stay touching.
- **Splitting, joining and deleting walls** keep items and points: a split moves them to the new wall, a join refuses to remove a wall that holds them, deleting a wall removes what was on it. When a rejoined half runs the other way, items swap side and corner units swap their blind end. This also fixed an existing bug where doors on a mirrored half kept their old swing and hinge.
- **3D**: every panel is a prism in its material's colour, with 128 mm handles; floors use the room's floor colour. Lights show only with ceilings on.
- **Editor**:
  - New tools: **Cabinet (K)**, **Furniture (U)**, **Electrical (E)**. While one is on, the side panel shows the catalogue (type, width with quick picks, front material; `[` `]` turn furniture). A ghost previews the placement from the command itself, so what you see is what the engine would accept; it snaps to wall ends, openings and neighbours, and Alt places freely.
  - Selecting a cabinet shows its sizes, counts, materials, position, a collapsible list of its panels with exact sizes, and Delete. Dragging moves it along its wall and snaps to neighbours.
  - Selecting a wall offers **Fill with base units**, **Fill with wall units** and **Fit worktop** for each side, named by the room it faces.
  - Room panel: floor finish. Design summary counts cabinets, furniture and points.

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| A kitchen of 12 units placed in 15 minutes | **Needs Lenny's hands to time.** By script it is exact: `twelve_unit_kitchen_by_script_is_exact` places 12 units with `run.fill` and checks every offset. In the app, the fill buttons do a whole wall in one click; `examples/kitchen-flat.json` builds a 17-unit kitchen (6 base, 7 wall, 1 tall, 1 corner, 1 filler, 2 worktops). |
| Changing one cabinet's width re-flows the run | `a_wider_cabinet_pushes_the_rest_of_its_run_along` and in the app: base unit i5 changed from 800 to 600 in the side panel; the run on that wall re-flowed and every panel size updated (back 800 → 600, bottom 764 → 564, doors 396 → 296) (screenshot below). |
| Every part's size is exact to the millimetre | `pw-parametric` tests: a 600 base unit has sides 720 × 554 × 18, bottom 564 × 554, back 720 × 600 × 6, door widths that add up to 593 (600 − 2 × 2 gap − 3 joint); no two panels overlap; every panel stays inside the unit; panels resize when the unit does. |

**Tests added:** pw-parametric 8, pw-engine `kitchen.rs` 14, pw-doc 3 (v2 files open, items round-trip, built-in colours), pw-mesh 1 (a cabinet stands on the floor against its wall). `cargo xtask ci` passes (fmt, clippy `-D warnings`, all tests, layers).

![Base unit selected: sizes, materials and its panels](img/stage4-item-panel.png)

![Placing a cabinet: the ghost snaps to the wall](img/stage4-place-cabinet.png)

![Plan and 3D side by side with the kitchen](img/stage4-plan-3d.png)

![Walk through the kitchen](img/kitchen-walk.png)

## Gaps closed after review (26 Dec)

- **Textures you supply.** A material can carry a PNG or JPEG (`material.update` with `texture: { file | image, size: [w, h] }`, or "Add picture…" in the Materials panel). The picture is stored in the design as a data URL, so the file carries it on desktop and web. Boards map it in the item's own frame with the picture's width along the grain; floors tile in plan millimetres. Both renderers sample it (GPU: one mipmapped array texture; CPU: bilinear), and glTF exports embed it.
- **Shadows.** One sun with a shadow map, the same map for both renderers: it is built on the CPU whenever the model changes and handed to the GPU packed in an RGBA8 image, so the app, the CLI pictures and the tests agree on every backend (WebGL2 included). With ceilings on, rooms are out of the sun, as they should be.
- **Drawer boxes** are parts now: sides, front, back (carcass board) and a 6 mm bottom, sized for ball-bearing side-mount runners (13 mm a side, the longest standard runner that fits).
- **Drilling** on the 32 mm system: shelf-pin holes under every shelf, hinge cups in every door (2 to 5 hinges by height), mounting-plate holes on the side the door hangs from. Holes are stored on their part, in the item's frame.
- **A refused placement shows where it would have gone**, dashed red with a cross (never colour alone), and the status line says why.

![Textures and shadows in the app](img/textures-and-shadows.png)

![Web build (WebGL2): the 3D view with shadows](img/web-stage5.png)

## Known gaps

- **Loose furniture may overlap other furniture** on purpose (chairs tuck under tables); it may not overlap walls or cabinets.
- Runner screw holes and carcass assembly holes (dowels or confirmat screws) are not drilled yet; only shelf pins and hinges are.
- One sun only: no room lights or ambient occlusion. Pictures are mapped per board, not per veneer sheet, so neighbouring doors do not continue one figure.
- Pictures are stored inside the design file. A design with several large photos becomes large; the browser keeps its autosave in local storage, which holds a few megabytes at most.
- The 12-units-in-15-minutes check still needs your hands.
