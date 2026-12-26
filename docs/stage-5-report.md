# Stage 5 report: drawings and export

## What was built

- **Electrical layer** (`pw-doc`, `pw-engine::elec`): sockets, double sockets, switches, cooker units (on a wall side, at a height: 300 / 1200 / 1100 mm by default) and lights and spotlights (on the ceiling). Every point has a circuit name; a switch lists the lights it turns on. Commands: `electrical.add` (with `at`, it finds the nearest wall within 600 mm), `electrical.update | delete | link | list`. Deleting a light unlinks it from its switches.
- **Plan drawing** (`pw-drawings`): cabinets, worktops and furniture as filled outlines with door lines and width labels; wall units dashed and drawn over the walls; electrical symbols set 130 mm off the wall (S, SS, SW, CU, crossed circles for lights), dashed bowed lines from each switch to its lights, and circuit labels. Electrical points can be shown or hidden (View → "Electrical points on the plan").
- **Elevations** (`pw_drawings::elevation`): one per wall face that holds something. Each shows the wall, floor line, doors and windows (with the hinge side marked), cabinet fronts with dashed hinge triangles, worktops, electrical points with their heights ("h 1200"), and dimension chains along the bottom and up the side.
- **The drawing set** (`sheets::drawing_set`): floor plan, electrical layout (with a legend that counts each symbol), then elevations A, B, C… named by room and wall.
- **PDF** (`pw_drawings::pdf`, written by hand, no new dependency): A3 landscape, title block (project, sheet title, scale, date, sheet number), notes panel, scale bar. The scale is the largest standard one (1:10 … 1:200) that fits each sheet. Text uses the PDF's built-in Helvetica with a width table, so labels centre properly.
- **DXF** (`pw_drawings::dxf`): R12 (the version every CAD program reads), 11 named layers (WALLS, FLOORS, DOORS, WINDOWS, ROOMS, DIMENSIONS, CABINETS, WALL-UNITS, ELECTRICAL, LABELS, SHEET), a DASHED line type, millimetre units, y flipped to CAD's up; plan and elevations sit side by side with 3 m gaps.
- **glTF** (`pw_mesh::gltf`): the 3D model as one `.gltf` file with its buffer embedded, one material per colour, glass blended.
- **Commands and CLI**: `export.svg` (with `electrical`), `export.elevation`, `export.pdf`, `export.dxf`, `export.gltf`; the CLI takes `--pdf`, `--dxf`, `--gltf` and `--title`. In the app: File → Export drawing set (PDF), Export drawings for CAD (DXF), Export 3D model (glTF). The desktop app also opens a `.planwright` file passed on the command line.

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| A PDF set a carpenter and an electrician can work from | `examples/kitchen-flat.json` exports a 7-sheet A3 set: floor plan and electrical layout at 1:50 (with legend), five elevations at 1:20 or 1:25 depending on wall length (two below). `pdftotext` reads every label, m² included. **Whether it is enough to build from is Lenny's call, ideally with a carpenter looking at it.** |
| The DXF opens in a CAD program with layers intact | `ezdxf` (a Python CAD library) opens it and its audit finds **0 errors**: 13 layers (our 11 plus `0` and `Defpoints`), 834 entities. **Not yet opened in AutoCAD, LibreCAD or similar**; that needs a desktop with one. |
| glTF | `pygltflib` loads it; 15 primitives, materials as expected. |

**Tests added:** pw-engine `drawing_set.rs` 3 (the example is consistent; the set has plan, electrical and elevations; an elevation shows the cabinets on its face), `kitchen.rs` electrical linking, pw-drawings PDF (largest fitting scale; ASCII file with correct cross-reference and stream lengths), DXF (layers and entities written), sheet lettering past Z. `cargo xtask ci` passes.

![Floor plan sheet](img/stage5-sheet-plan.png)

![Elevation sheet](img/stage5-sheet-elevation.png)

## Gaps closed after review (26 Dec)

- **PDFs print in IBM Plex** (Sans, SemiBold and Mono), embedded whole and compressed, like the app. Numbers and dimensions are in Plex Mono.
- **DXF**: walls and cut boards get SOLID fills on their own layer (FILLS, so they can be switched off), and dimensions are real DIMENSION entities with their drawn look in anonymous blocks, which CAD programs can read and restyle. ezdxf's audit: 0 errors.
- **Elevations show what stands in front of the wall** faintly: cabinets on the side walls in profile, furniture in the nearer half of the room.
- **Cabinet sections**: every kind of cabinet in the design cut through its front, three to a sheet at 1:20, with the worktop over base units, drawer boxes, shelves, plinth set-back and the dimensions a carpenter needs. They end the drawing set.
- **Elevation SVG from the app**: select a wall, "Export elevation (SVG)" for each face.

![Cabinet sections sheet](img/stage5-sheet-sections.png)

## Known gaps

- Fonts are embedded whole, not subset: each PDF carries about 130 KB of fonts.
- DXF fills are SOLID triangles (R12 has no hatch); dimension text height is fixed, not a CAD dimension style.
- **Electrical suggestions** (heights and spacing by rule) are stage 7.
- Opening the DXF in a real CAD program, and a carpenter and an electrician reading the PDF set, still need you.
