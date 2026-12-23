# PHASE 1B — 2D floor-plan editor

> **Prerequisites:** Phase 1A is complete and its checkpoint passed. Read `AGENTS.md` and `docs/phase-1a-report.md` first.
> This phase builds the editor UI on top of the existing `src/lib/design/` library. **Do not reimplement geometry or topology inside React components** — call the library. If the library is missing something, add it to the library (with tests) first.
> Do not start Phase 2 (3D). Stop at the checkpoint.

---

## 0. Goal of this phase

A designer can open a design and, with mouse and keyboard only:
- draw walls precisely (snapping, typed lengths, angle locking),
- select, move, resize and delete walls and vertices,
- place doors and windows on walls and edit them,
- see live dimensions, room labels and areas,
- undo/redo everything,
- and have all of it autosaved safely.

The feel to aim for: the precision of a CAD tool with the calm, uncluttered UI of Linear.

---

## 1. Architecture

### 1.1 Server/client boundary
- `src/app/(editor)/designs/[designId]/page.tsx` stays a **Server Component**. It loads the design, runs `parseDesignDocument`, and renders:
  ```tsx
  <EditorRoot designId={...} designName={...} projectId={...} projectName={...}
              initialDocument={doc} initialVersion={version} />
  ```
  Only serialisable props cross the boundary (plain JSON — no class instances, no Maps, no functions).
- `src/features/editor/components/editor-root.tsx` has `'use client'` on line 1. **Everything below it is client-side.** No other file in the editor needs `'use client'` unless it is imported directly by a Server Component (none should be).
- Server action `saveDesign(designId, expectedVersion, document)` in `src/features/designs/actions.ts` calls the `save_design` RPC, re-validates the document with `parseDesignDocument` on the server first (never trust the client), and returns `{ ok: true, version } | { ok: false, error: 'VERSION_CONFLICT' | 'INVALID_DOCUMENT' | 'UNAUTHENTICATED' | 'UNKNOWN', issues?: string[] }`.

### 1.2 State: Zustand store **per editor instance**
Do not use a global module-level store (it would leak state between designs on client-side navigation). Use `createStore` from `zustand/vanilla` inside a React context provider created in `EditorRoot` with `useRef`, and a `useEditorStore(selector)` hook.

Store shape (`src/features/editor/store/editor-store.ts`):
```ts
type EditorState = {
  doc: DesignDocument;               // committed document (source of truth)
  preview: DesignDocument | null;    // transient doc during a drag; rendered instead of doc when set
  history: { past: DesignDocument[]; future: DesignDocument[] }; // cap at 200 entries
  tool: 'select' | 'wall' | 'door' | 'window' | 'pan';
  selection: { kind: 'none' } | { kind: 'walls'; ids: WallId[] }
           | { kind: 'vertex'; id: VertexId } | { kind: 'opening'; id: OpeningId };
  hover: Hit | null;
  viewport: { x: number; y: number; zoom: number }; // see §2
  draft: WallDraft | null;           // in-progress wall chain while drawing
  settings: { snapGrid: boolean; snapObjects: boolean; orthoLock: boolean; showDimensions: boolean; showRoomLabels: boolean };
  save: { status: 'saved' | 'dirty' | 'saving' | 'error' | 'conflict'; version: number; lastSavedAt: number | null; error?: string };
};
```

Rules:
- **Every committed change goes through one function**: `commit(nextDoc, label)` → pushes the current `doc` to `past`, clears `future`, sets `doc`, marks save `dirty`. Topology functions return errors instead of throwing; on error, do not commit and show a short toast with a human-readable message (map each error code to copy, e.g. `TOO_SHORT` → "Walls must be at least 100 mm long").
- **Drags update `preview` only** (computed from `doc` + the current pointer delta) and commit once on pointer-up. One drag = one undo step.
- Typing into a numeric field commits on Enter or blur, not on every keystroke.
- Undo/redo swaps `doc` with history entries and clears `preview` and any selection that refers to IDs that no longer exist.
- Derived data (wall outlines, rooms, dimensions) is computed with memoised selectors from `preview ?? doc`; never stored in the store.

### 1.3 File layout
```
src/features/editor/
  components/
    editor-root.tsx           # 'use client'; provider, layout, keyboard handler, autosave hook
    top-bar.tsx               # breadcrumb, design name, save status, undo/redo buttons
    toolbar.tsx               # left vertical tool rail
    properties-panel.tsx      # right panel, switches on selection kind
    status-bar.tsx            # bottom: cursor coords, zoom %, snap toggles
    canvas/
      plan-canvas.tsx         # the <svg>; pointer handling dispatch
      grid-layer.tsx
      walls-layer.tsx
      openings-layer.tsx
      rooms-layer.tsx
      dimensions-layer.tsx
      selection-layer.tsx     # handles, highlights
      draft-layer.tsx         # in-progress wall chain + rubber band
      length-input-overlay.tsx
  store/
    editor-store.ts
    editor-context.tsx
    selectors.ts
  tools/
    select-tool.ts
    wall-tool.ts
    opening-tool.ts
    pan-tool.ts
    types.ts                  # Tool interface (see §4)
  lib/
    viewport.ts               # screen <-> world transforms (pure, tested)
    hit-test.ts               # pure, tested
    snapping.ts               # pure, tested
    format.ts                 # mm / m² formatting
  hooks/
    use-autosave.ts
    use-keyboard-shortcuts.ts
```
All file names lowercase kebab-case. Pure helpers under `src/features/editor/lib/` get unit tests.

---

## 2. Rendering: SVG with a world-space transform

- Use **one `<svg>`** filling the canvas area. Render world geometry (millimetres) inside a `<g transform="matrix(zoom,0,0,zoom,x,y)">`. +y is down, matching the stored data — no flipping.
- `zoom` = screen pixels per millimetre. Range **0.01 to 2** (i.e. 10 px per metre to 2 px per mm). Default: fit the plan to the viewport with 10% padding; for an empty plan, centre the origin at zoom 0.08.
- Lines that should stay crisp regardless of zoom (grid, selection outlines, dimension lines) use `vector-effect="non-scaling-stroke"`.
- **Text (dimensions, room labels) must not scale with zoom.** Render text in a separate screen-space `<g>` (no transform) and position each label by converting its world point to screen coordinates. Font: IBM Plex Mono, 11px, with a 3px halo (`paint-order: stroke`, stroke = canvas colour) so labels stay legible over walls.
- `viewport.ts`: `worldToScreen`, `screenToWorld`, `zoomAt(viewport, screenPoint, factor)` (zoom towards the cursor), `fitToBounds`. Unit-test these.
- Performance target: smooth (60 fps) panning and dragging with **300 walls and 100 openings**. Memoise each layer with `React.memo`; components subscribe to narrow store slices. Add a dev-only `?stress=1` URL flag that loads a generated 300-wall plan into the editor to test this (do not save it).

### 2.1 Visual specification
| Element | Style |
|---|---|
| Canvas background | `--canvas-bg` |
| Minor grid | every 100 mm, `--grid-minor`, 1px; hidden when 100 mm < 8 screen px |
| Major grid | every 1000 mm, `--grid-major`, 1px |
| Origin | small cross, `--grid-major` |
| Wall body | outline polygons from `wall-outline.ts`, fill `--wall`, no stroke. Union of walls must look seamless at joins |
| Wall hover | 2px outline `--accent-signal` at 40% opacity |
| Wall selected | fill stays; 2px outline `--accent-signal`; vertex handles shown |
| Vertex handle | 8px screen-size square, white fill, 1.5px `--accent-signal` stroke; hovered: filled `--accent-signal` |
| Door | gap cut in the wall (render the opening as a canvas-coloured rectangle over the wall, slightly larger than the wall thickness), a 1.5px leaf line from the hinge, and a 90° swing arc (dashed 1px) on the `swing` side |
| Window | gap plus three thin parallel lines across the wall thickness (standard window symbol) |
| Room | very light fill (`--accent-signal` at 3%) only on hover; label at the polygon's visual centre: name on line 1 (Plex Sans 12px, 500), area on line 2 (Plex Mono 11px, e.g. `12.40 m²`) |
| Draft wall | dashed outline polygon at the live thickness, `--accent-signal` |
| Snap indicator | small orange circle at the snap point + a 1px dashed guide line to the aligned vertex |

---

## 3. Layout and chrome

```
┌──────────────────────────────────────────────────────────────┐
│ Top bar (48px): ← Project / Design name     Saved ✓   ↶ ↷   │
├────┬─────────────────────────────────────────────┬───────────┤
│Tool│                                             │Properties │
│rail│               Plan canvas                   │panel      │
│56px│                                             │288px      │
├────┴─────────────────────────────────────────────┴───────────┤
│ Status bar (28px): X 3 450  Y 1 200 mm   Zoom 42%   Grid ☑ Snap ☑ Ortho ☐ │
└──────────────────────────────────────────────────────────────┘
```
- Full viewport height; the canvas fills the remaining space and resizes with the window (use a `ResizeObserver`).
- Minimum supported width 1024px. Below that, show a full-screen message: "The editor needs a larger screen (at least 1024px wide)." Don't attempt a mobile editor.
- Tool rail buttons: icon-only, 40px square targets, `aria-label`, tooltip showing name and shortcut, `aria-pressed` for the active tool. Icons from `lucide-react` (install it).
- Numbers in the status bar use Plex Mono with thin-space thousands separators (`3 450`).
- The design name in the top bar is editable inline (click → input → Enter saves via the existing rename action).

---

## 4. Tools

Define a `Tool` interface in `tools/types.ts`:
```ts
interface Tool {
  id: EditorState['tool'];
  cursor: string;                         // CSS cursor
  onPointerDown(ctx: ToolContext, e: CanvasPointerEvent): void;
  onPointerMove(ctx: ToolContext, e: CanvasPointerEvent): void;
  onPointerUp(ctx: ToolContext, e: CanvasPointerEvent): void;
  onKeyDown?(ctx: ToolContext, e: KeyboardEvent): boolean; // true = handled
  onCancel(ctx: ToolContext): void;       // Escape or tool switch
}
```
`CanvasPointerEvent` carries the world point (raw), the snapped world point, the hit-test result, and modifier keys. `plan-canvas.tsx` uses **pointer events with `setPointerCapture`** so drags continue outside the SVG, and dispatches to the active tool.

### 4.1 Global navigation (works in every tool)
- Mouse wheel / trackpad scroll: zoom towards the cursor (`ctrlKey` from a pinch also zooms). Shift + wheel pans horizontally.
- Middle-mouse drag, or holding **Space** + left drag: pan.
- `Ctrl/Cmd + 0`: fit plan to view. `Ctrl/Cmd + =` / `-`: zoom in/out around the canvas centre.
- Call `preventDefault()` on wheel only inside the canvas (attach the listener with `{ passive: false }`), so browser page zoom isn't triggered while the canvas is focused.

### 4.2 Select tool (`V`)
- Hit-test priority: vertex handle (8px screen radius) → opening → wall → room (inside a closed room polygon) → nothing.
- Click selects; Shift+click adds/removes walls to a multi-selection; click on empty space clears.
- Drag on empty space draws a selection rectangle; walls whose centreline lies fully inside are selected.
- Drag a **vertex**: moves it (connected walls follow) via `moveVertex`.
- Drag a **wall body**: moves the wall perpendicular to its own direction by default (both vertices translate along the normal) via `moveWall` — this is how designers push a wall. Hold Alt to move freely.
- Drag an **opening**: slides it along its wall (`updateOpening` with a new offset, clamped by `findOpeningPlacement`). Dragging it onto a different wall moves it to that wall if it fits.
- `Delete`/`Backspace`: deletes the selection (walls via `deleteWall`, openings via `deleteOpening`). A vertex selection deletes all walls connected to it, after a confirmation toast with an Undo action.
- Arrow keys nudge the selection by 10 mm (Shift: 100 mm). Each key press is one undo step, but consecutive nudges within 500 ms of each other merge into a single undo step.

### 4.3 Wall tool (`W`)
- Click to set the start point; move to see a live draft wall; click to set the end. Drawing **continues as a chain** from the last point.
- Finish the chain with **Enter**, **Escape**, double-click, or by clicking the chain's first point (which closes the loop).
- Live readout near the cursor: length in mm and angle in degrees.
- **Typed length:** while a draft segment is active, typing digits opens `length-input-overlay.tsx` beside the cursor (pre-focused input, Plex Mono). Enter commits a wall of exactly that length in the current direction. Accept `3450`, `3450mm`, `3.45m`, `345cm`; reject anything else with an inline message. Tab switches the field to an angle input.
- Ortho lock: holding **Shift** constrains to 0°/90°/180°/270°; the status bar toggle makes it permanent. Without ortho, angles snap to 15° increments when within 3° of one.
- Thickness and height for new walls come from the properties panel (when nothing is selected in wall tool, the panel shows "New wall" defaults: thickness, height — editable).
- Every placed segment is committed immediately via `addWall` (so chains can be undone segment by segment). If `addWall` returns an error, keep the draft and show the error toast.

### 4.4 Door tool (`D`) and window tool (`N`)
- Hovering over a wall shows a ghost of the opening at the cursor position (default sizes from `DEFAULTS`), snapped to 10 mm along the wall, clamped by `findOpeningPlacement`. Show the distance from the ghost's edges to the nearest wall ends (or nearest neighbouring openings) as live dimensions.
- If it doesn't fit anywhere on that wall, show the ghost in red and a tooltip "Doesn't fit on this wall".
- Door side/hinge: the side of the wall the cursor is on decides `swing`; pressing **F** while placing flips the hinge.
- Click to place. The tool stays active to place more; Escape returns to Select.

### 4.5 Pan tool (`H`)
Left drag pans. Mainly for trackpad users.

---

## 5. Snapping (`lib/snapping.ts`, pure and tested)

Given a raw world point and context, return `{ point, kind, guide? }`. Order of precedence, with tolerances measured in **screen pixels** (convert using zoom):
1. **Existing vertex** within 10px → `kind: 'vertex'`.
2. **Point on a wall centreline** within 8px → `'edge'` (enables T-junctions).
3. **Alignment**: x or y equal to an existing vertex's x or y within 6px → `'align-x' | 'align-y'`, with a dashed guide line to that vertex (can combine x and y).
4. **Angle snap** (wall tool, relative to the chain's last point) as in §4.3.
5. **Grid** (when enabled): nearest multiple of `meta.gridSize`.
6. Otherwise the raw point rounded to 1 mm.

Holding **Ctrl/Cmd** while moving temporarily disables all snapping. Object snapping and grid snapping have separate toggles in the status bar.

---

## 6. Dimensions (`dimensions-layer.tsx`)

- When **Show dimensions** is on: every wall shows its centreline length (rounded to the nearest mm) on a dimension line offset 300 mm (world) outward from the wall, on its `positive` side for exterior walls. Hide a wall's label when the wall is shorter than 40 screen px.
- The **selected** wall additionally shows its inner and outer face lengths (from the outline polygon) on each side.
- During any drag, show live dimensions for every wall being changed.
- **Editable dimensions:** double-click a wall's dimension label → inline numeric input → Enter calls `setWallLength`. Which end stays fixed: the vertex that has more connected walls; if tied, vertex `a`. Show which end is anchored with a small pin icon while editing.

---

## 7. Properties panel (right, 288px)

Content depends on the selection. Every numeric field: label above, Plex Mono input, unit suffix ("mm"), validates against the schema ranges, commits on Enter/blur, reverts on Escape, shows the range in an error message when out of bounds ("Thickness must be 50–600 mm").

| Selection | Fields |
|---|---|
| Nothing (select tool) | Design summary: wall count, total wall length (m), room list with areas (click a room to zoom to it) |
| Wall tool, nothing selected | Defaults for new walls: thickness, height |
| One wall | Length (editable, uses `setWallLength`), thickness, height, angle (read-only in this phase), "Split at midpoint", "Delete wall" |
| Several walls | Count; thickness and height (show "Mixed" placeholder when values differ; setting a value applies to all as one undo step) |
| Vertex | X, Y (editable, uses `moveVertex`), number of connected walls |
| Door | Width, height, offset from wall start (to the opening's **edge**, which is more natural for designers — convert to/from the stored centre offset), hinge (a/b segmented control), swing (positive/negative), "Flip" button, "Delete" |
| Window | Width, height, sill height, offset from wall start (edge), "Delete" |

Room renaming is out of scope (rooms aren't stored yet) — show names as read-only.

---

## 8. Keyboard shortcuts (`use-keyboard-shortcuts.ts`)

| Key | Action |
|---|---|
| V / W / D / N / H | Select / Wall / Door / Window / Pan tool |
| Esc | Cancel the current operation; if idle, clear the selection; from another tool, return to Select |
| Enter | Finish the wall chain |
| Delete / Backspace | Delete selection |
| Ctrl/Cmd + Z | Undo |
| Ctrl/Cmd + Shift + Z, Ctrl + Y | Redo |
| Ctrl/Cmd + A | Select all walls |
| Ctrl/Cmd + 0 | Fit to view |
| Arrow keys (+Shift) | Nudge 10 mm (100 mm) |
| Shift (hold) | Ortho lock while drawing |
| Ctrl/Cmd (hold) | Disable snapping |
| Space (hold) | Temporary pan |
| F | Flip door hinge while placing/selected |
| ? | Open a shortcuts cheat-sheet dialog |

**Shortcuts must not fire while focus is in an input, textarea or contenteditable element** (check `e.target`), except Escape, which blurs the input.

---

## 9. Autosave (`use-autosave.ts`)

- When `save.status` becomes `dirty`, debounce **1500 ms** and then save. While a save is in flight, further changes queue exactly one follow-up save (never run two saves concurrently).
- On success: store the new `version`, status `saved`.
- On `VERSION_CONFLICT` (the design was changed in another tab): status `conflict`; stop autosaving; show a blocking banner: "This design was changed in another tab or window." with two buttons — **Reload theirs** (discards local changes, reloads the page) and **Keep mine** (fetches the latest version number, then saves the local document over it). Never silently overwrite.
- On network error: status `error`; retry with backoff 2 s, 5 s, 10 s, 30 s; the top bar shows "Offline — retrying" with a manual "Retry now".
- On `INVALID_DOCUMENT`: status `error`, show the issues in a dialog, and do not retry (this indicates a bug — log the issues with `console.error` in development).
- `beforeunload`: if status is `dirty`, `saving` or `error`, prompt the browser's "Leave site?" warning.
- Save status indicator in the top bar: "Saved" (with check), "Saving…", "Unsaved changes", "Offline — retrying", "Conflict". Use `aria-live="polite"`.

---

## 10. Accessibility

- The canvas `<svg>` has `role="application"` and an `aria-label` describing the design ("Floor plan editor, 12 walls, 3 rooms").
- The canvas is focusable (`tabIndex={0}`) and shows a visible focus ring; keyboard shortcuts work when it is focused.
- Selection changes are announced through a visually hidden `aria-live="polite"` region ("Wall selected, 3 450 millimetres").
- Every action reachable by mouse in the properties panel is reachable by keyboard.
- Orange `--accent-signal` (#E8590C) on the paper background is **below 4.5:1 for small text** — use it only for strokes, handles and icons, never for body text. Error text uses a darker red that passes 4.5:1.

---

## 11. Tests

Unit tests (Vitest, pure functions):
- `viewport.ts`: round-trip world↔screen; `zoomAt` keeps the point under the cursor fixed; `fitToBounds`.
- `snapping.ts`: each snap kind, precedence order, tolerance scaling with zoom, Ctrl disabling.
- `hit-test.ts`: priority order; picking a wall by its outline (not just centreline); picking an opening over its wall.
- `format.ts`: mm formatting with thin spaces; m² to 2 decimals; length-input parsing (`3450`, `3450mm`, `3.45m`, `345cm`, invalid inputs).
- Store: `commit`/undo/redo order; drag producing exactly one history entry; history cap of 200; nudge merging within 500 ms; selection cleaned up after undo removes a selected wall.

Install `@testing-library/react` + `jsdom` and add at least one component-level test for the properties panel (entering an out-of-range thickness shows the error and does not commit).

---

## 12. Checkpoint — Definition of done for 1B

Verify each item and report the result:

1. `npm run typecheck`, `npm run lint`, `npm test`, `npm run check:casing` and `npm run build` all pass.
2. **Manual scenario A — rectangle by typing:** in a new design, choose the wall tool, click a start point, then type `5000` Enter, move down and type `4000` Enter, move left and type `5000` Enter, then click the start point to close. Result: 4 walls, 1 room labelled with an area. With 200 mm walls, the inner area should be 4.8 m × 3.8 m = **18.24 m²** (or the centreline area 20.00 m² if insetting was deferred in 1A — state which).
3. **Scenario B — internal wall:** draw a wall from the middle of the top wall to the middle of the bottom wall. Result: the top and bottom walls each split into 2 (6 walls + the new one = 7 walls total), and **2 rooms** appear with correct areas.
4. **Scenario C — openings:** place a door on the internal wall and a window on each exterior long wall. Drag the door along its wall; it stops at the clamped limits. Flip its hinge. Edit the window sill to 1000 mm.
5. **Scenario D — editing:** drag a corner vertex; connected walls follow and mitres stay clean. Push a wall with the select tool. Double-click a dimension and set it to 6000; the correct end stays fixed.
6. **Undo/redo:** undo all the way back to an empty plan, then redo all the way forward; the final plan is identical.
7. **Autosave:** make a change, wait 2 s, refresh — the change persisted. Open the same design in two tabs, change both — the second save shows the conflict banner, and both buttons behave as specified.
8. **Performance:** `?stress=1` pans and drags smoothly; note the measured frame time from the browser's performance panel in the report.
9. **Keyboard-only:** select a wall with the canvas focused, change its thickness through the properties panel, and delete it, without using the mouse after focusing the canvas.
10. Write `docs/phase-1b-report.md`: files created, screenshots of scenarios A–C, any deviations and why, known bugs, and anything Phase 2 (3D) needs to know about the data.

**Stop here. Do not start Phase 2.**
