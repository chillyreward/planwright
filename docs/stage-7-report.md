# Stage 7 report: automation and AI

**Checkpoint (from the plan):** a photographed hand sketch becomes an editable plan that the designer only corrects; every AI change can be undone in one step.

## What was built

### One way in for every helper
- **`batch.run` and `batch.preview`** (`pw-engine/src/batch.rs`): a list of steps runs as one change, all or nothing, one undo step; a preview runs them on a copy and says what would be added, changed or removed, or which step would be refused and why. Batches cannot nest; `undo` cannot run inside one.
- **Confined files** (`pw-engine/src/files.rs`): every file a command reads or writes goes through one place. A session can be limited to given folders (paths are resolved first, so `..` and links cannot lead out), or to no files at all. The desktop app and the CLI are unlimited, as before; MCP, Python and the AI service are confined.
- **Suggestions in the app** (`pw-ui/src/editor/suggest.rs`): steps from any helper are drawn on the plan as the design would be, with what they add outlined in the accent colour, and a bar: *what it changes · Apply · Discard*, with the helper's notes. Nothing changes until Apply; Apply is one undo step. If the design changes underneath, the suggestion is checked again; a step that would now be refused is named and Apply is not offered.

### MCP server and control channel
- **`pw-mcp`** (`planwright-mcp`): Model Context Protocol over stdio. Tools: `commands`, `run`, `apply` (with `preview`), `document`, `picture` (quick view or photo render, returned as an image). Headless it owns a session (`--open`, file access only under `--root` folders); bridged (`--connect 127.0.0.1:PORT --token …`) it drives the running desktop app, so the designer watches and can undo anything the agent did.
- **Control channel** in the desktop app: `planwright --control 7341` listens on 127.0.0.1 only; every request must carry the token printed at start (or set in `PLANWRIGHT_CONTROL_TOKEN`). Requests run in the window like menu commands; `ui.layout`, `ui.production`, `ui.screenshot` and `ui.suggest` drive the window itself. The screenshots below were taken through it.

### Python
- **`pw-py`** (PyO3, built with maturin): `planwright.Session().run(...)`, `.batch(...)`, `.preview(...)`, `.undo()`, `.document()`, `planwright.commands()`. Refusals raise `planwright.Refused`. File commands are off. The crate is outside the Cargo workspace (it links Python); CI builds and tests it in a new `python` job.
- **The assistant service** (`services/ai`, FastAPI, `planwright-ai` on 127.0.0.1:8765). Every answer is engine steps, run in order on a copy of the designer's design with the bindings and checked again as one batch before they leave:
  - **Plans from photos and scans** (no model): finds the sheet and flattens it, evens out light and shadow, keeps long pen strokes (writing and specks dropped), finds straight strokes, squares them to the drawing's own angle, joins strokes of one wall, closes corners and T-junctions, finds doorway gaps. Scale from the longest wall's length when the designer types it; without it the longest wall is taken as 4 000 mm and the notes say so.
  - **Plans from CAD PDFs**: walls straight from the PDF's lines; both faces of a wall become a centreline with the thickness between them; doorway gaps become doors; 1:50 unless a length is given.
  - **Layouts from descriptions** (no model): room size, kitchen shape (straight, L, U, galley), window, door (at the end away from the cabinets), sink under the window, hob, fridge or tall unit at the end, wall units or none. Base units, worktops, wall units, and sink and hob cut-outs come from the same commands the designer uses.
  - **With a model** (optional, `PLANWRIGHT_AI_PROVIDER=anthropic|openai`, key only in the environment): sketches are read by the model, written dimensions included, and free sentences become layouts. Only a short list of commands is allowed; a step the engine refuses is dropped with a note; if nothing usable comes back, the rules' answer is used and the notes say so. The OpenAI-style option covers a model on the designer's own machine (Ollama, LM Studio).
- In the app, **Assist** › *Plan from a photo, scan or PDF…*, *Lay out from a description…*, *Service…*.

### Electrical suggestions from rules
`electrical.suggest` (no service needed): sockets above worktops (kept away from sinks), a cooker unit beside each hob, sockets along room walls (not behind cabinets, in openings or crowded together), ceiling lights by floor area (or spotlights), and a switch on the latch side of a door in each room, linked to that room's lights. Every rule is a number the designer sets; a rule left out is off. The defaults are examples, not regulations, and the suggestion says so. **Assist › Suggest electrical points.**

### Photo renders
`pw-mesh/src/trace.rs`: a path tracer over the same model as the 3D view, with a bounding volume hierarchy (binned surface-area heuristic). Light from the sky, the sun (the same direction as the 3D view) and the electrical layout's ceiling lights and spotlights. Matt surfaces, a thin glossy coat on cabinet paint, door leaves and fittings; glass passes light and tints it. Windows are sampled directly as light "portals", which is what makes rooms clean quickly; an edge-aware filter guided by normals, albedo and depth removes what noise is left. Progressive: the picture improves sample by sample (every core on the desktop; a few rows per frame in the browser). Depth, normal and edge passes come with it for guiding an image model. **Assist › Photo render…**, `render.photo`, `planwright-cli render … --photo --samples 48 --guides`, and MCP `picture`.

New commands: `batch.run`, `batch.preview`, `electrical.suggest`, `render.view`, `render.photo`.

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| A photographed hand sketch becomes an editable plan | `test_a_photographed_hand_sketch_gives_the_walls_within_a_correctable_margin` (services/ai): ten test photos of one hand-drawn plan (wobbly pen of uneven weight, overshooting corners, handwritten labels and dimensions, a door swing, the page turned 4°, photographed at an angle on a desk with a shadow, noise, JPEG). Every wall is found within 250 mm of where it was drawn (4 % of the plan's size), no wall is invented, both doorways are found. In the app: the photo below became 7 walls and 2 doors, 6 000 × 4 010 mm, the inner wall 10 mm from where it was drawn. |
| … that the designer only corrects | The walls are ordinary walls: drag, type a length, delete. `test_the_reading_becomes_steps_the_engine_accepts_as_one_change`: the two rooms close. |
| Every AI change can be undone in one step | Engine: `electrical_suggestions_change_nothing_until_applied_and_undo_in_one_step`, `a_batch_is_all_or_nothing_and_previews_say_which_step_fails`. MCP: `an_agent_can_list_tools_draw_walls_preview_apply_and_undo`. Python: `test_commands_run_refuse_preview_batch_and_undo`; the sketch and layout tests undo whole plans in one step. In the app: Apply then Undo removed all 32 suggested electrical points; Redo put them back. |
| Agents stay inside their folders | `a_confined_session_cannot_read_or_write_outside_its_folders` (outside, `..`, `/etc`), `files_outside_the_given_folders_are_refused` (MCP), `test_files_are_python_s_business`. |
| A model's answer is checked, not trusted | `test_anthropic_reads_a_sketch_and_the_engine_checks_it`, `test_an_openai_style_local_model_lays_out_a_room_and_bad_steps_are_dropped` (a `file.save` to `/etc/passwd` and a door on a wall that does not exist are both dropped and named). These use canned answers in each service's own format; no key and no network. |
| The renderer is right | `a_matt_plane_under_an_even_sky_reflects_its_albedo` (the furnace test), `sampling_the_windows_gives_the_same_light_as_finding_them_by_bouncing` (the portal shortcut adds no light of its own), `the_bvh_finds_the_same_nearest_hit_as_testing_every_triangle`, same settings same picture. |

**Tests added:** pw-mesh 4, pw-engine 5 (`tests/stage7.rs`), pw-mcp 4, pw-py 3 (Python), services/ai 30 (Python). `cargo xtask ci` passes; `pytest` passes for both Python packages.

![A test photo of a hand sketch](img/stage7-hand-sketch.jpg)

![The sketch as a suggestion: 7 walls and 2 doors, Apply or Discard](img/stage7-sketch-suggestion.png)

![An L-shaped kitchen from a description](img/stage7-layout-suggestion.png)

![Electrical points from the rules, before Apply](img/stage7-electrical-suggestion.png)

![The Assist menu](img/stage7-assist-menu.png)

![Photo render, 960 × 600, 48 samples](img/stage7-photo-render.png)

![The photo render window, part way](img/stage7-photo-window.png)

![Edge pass for guiding an image model](img/stage7-edges-pass.png)

## Known gaps

- **Without a model, sketches give walls and doorways only**: windows, written dimensions and room names are not read, and the scale needs one typed length. The ten test photos are generated, not real photos of real sketches; real paper, pencils and phones will find cases they miss. A model reads more, but needs a key (or a local model) and its reading is only as good as the model.
- **Scanned PDFs** have no lines to read: send the page as a picture. Doors drawn without a gap in the wall are not found.
- **Layouts by rules** cover one rectangular room with the phrases listed; islands, angled walls and several rooms need a model or the designer.
- **Electrical rules are examples.** Heights, spacing and which rooms get what must be set to the regulations the designer works to (and an electrician's judgement). Switches are placed for each room's first door only.
- **Photo renders are slow on two cores** (960 × 600 at 48 samples took about three minutes here; a typical laptop with more cores is quicker) and are not yet photoreal in materials: no textures for reflections, no roughness per material, no area lights shaped like the fittings. Thin streaks can remain where the filter meets fine detail.
- The suggestion preview shows on the plan; the 3D view shows the design as it is until Apply.
- The app does not send a token to the assistant service; keep the service on 127.0.0.1 or put it behind your own access control.
- The browser build was not built here (no WebAssembly target in this environment); the CI web job builds it.
