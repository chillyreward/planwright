# PROJECT CONTEXT — Interior Design 3D Tool (codename: Planwright)

> This file lives at the repo root as `AGENTS.md` (keep a copy at `docs/PROJECT_CONTEXT.md`).
> Every phase prompt assumes you have read this file first. If a phase prompt and this file conflict, the phase prompt wins for that phase only — then update this file.
> "Planwright" is a placeholder product name. Keep it in one constant (`src/lib/brand.ts`) so it can be renamed in one place.

---

## 1. Product

A browser-based design tool for **interior designers**. A designer:

1. Draws a floor plan (walls, doors, windows) in a precise 2D editor.
2. Sees it as a 3D model and walks through it.
3. Places cabinets and furniture whose sizes can be changed (parametric).
4. Exports professional outputs: floor plans, elevations, electrical layouts, renders, quotes and a cut list / bill of materials (BOM).
5. Uses AI to generate layouts from text, produce photoreal renders, import floor plans, and suggest electrical layouts.

Reference products: OPPEIN's design software, Coohom, 2020 Design. Target users are professionals, so **precision (millimetres) beats convenience**: every value must be enterable as an exact number.

## 2. Phase roadmap (do not build ahead of the current phase)

| Phase | Scope |
|---|---|
| 1A | Scaffold, auth, projects/designs CRUD, design document schema, pure geometry library + tests |
| 1B | 2D floor-plan editor (walls, doors, windows, dimensions, rooms, undo/redo, autosave) |
| 2 | 3D view generated from the design document (React Three Fiber) |
| 3 | Catalogue + parametric cabinets/furniture, materials |
| 4 | 2D drawings (plan, elevations, electrical layer), PDF + DXF export |
| 5 | Cut list / BOM / quote |
| 6 | AI services (Python FastAPI): text-to-layout, renders, floor-plan import, electrical suggestions |

## 3. Stack (pinned — do not upgrade majors without being told)

- **Next.js 14.2.x, App Router** (NOT 15). React 18. TypeScript `strict: true`.
  - In Next 14, route `params` and `searchParams` are **plain objects, not Promises**. Do not `await params`.
  - Use `useFormState` / `useFormStatus` from `react-dom` (React 18). **Do not use `useActionState`** (React 19 only).
- **Tailwind CSS 3.4.x** (NOT v4).
- **shadcn/ui** initialised with the CLI version compatible with Tailwind v3: `npx shadcn@2.3.0 init`. Do not run `shadcn@latest` (it targets Tailwind v4).
- **Supabase**: Postgres + Auth + Storage, via `@supabase/ssr` and `@supabase/supabase-js`.
- **Zustand 4** + `immer` for editor state. **Zod** for all schema validation (client and server).
- **Vitest** for unit tests. **nanoid** for IDs.
- Hosting: Vercel. Later phases add `three`, `@react-three/fiber`, `@react-three/drei` and a separate Python FastAPI service — **not in Phase 1**.

## 4. Repository conventions

- **All folder and file names are lowercase kebab-case** (`floor-plan-canvas.tsx`, not `FloorPlanCanvas.tsx`). React component *identifiers* are PascalCase; file names are not.
- **Import paths must match on-disk casing exactly.** The developer syncs through OneDrive on Windows, which previously caused a webpack path-casing bug. Windows will not catch a casing mismatch; Vercel's Linux build will. Never create two paths that differ only by case.
- Path alias `@/*` → `src/*`.
- Server-only modules start with `import 'server-only'`.
- Every server action file starts with `'use server'` on line 1 and exports only async functions.
- Client components have `'use client'` on line 1. Keep them as low in the tree as possible; pages and layouts stay Server Components unless there is a concrete reason.
- No `any`. No default exports except where Next.js requires them (`page.tsx`, `layout.tsx`, `route.ts`, etc.).
- Domain logic (geometry, topology, schema) lives in `src/lib/design/` and must be **pure TypeScript with no React, DOM or Supabase imports**, so it is testable and reusable in Phase 2 (3D) and Phase 6 (AI).

## 5. Folder structure (target)

```
src/
  app/
    (auth)/login/page.tsx
    (auth)/signup/page.tsx
    auth/callback/route.ts
    (app)/layout.tsx                    # app shell (sidebar/topbar)
    (app)/dashboard/page.tsx            # projects list
    (app)/projects/[projectId]/page.tsx # designs in a project
    (editor)/layout.tsx                 # full-screen, no app shell
    (editor)/designs/[designId]/page.tsx
    layout.tsx
    page.tsx                            # redirect: authed -> /dashboard, else /login
    globals.css
  components/ui/                        # shadcn generated
  components/app/                       # shared app components
  features/
    projects/actions.ts, components/
    designs/actions.ts, components/
    editor/                             # Phase 1B
  lib/
    brand.ts
    supabase/server.ts, client.ts, middleware.ts
    design/
      schema.ts        # Zod schema + inferred types (THE contract)
      defaults.ts      # default dimensions, empty document factory
      ids.ts           # prefixed id generators
      geometry/        # vec, segment, polygon, miter math
      topology/        # add/split/merge walls, room detection, invariants
  types/database.ts    # generated Supabase types
middleware.ts
supabase/migrations/
```

## 6. Units and coordinate system (critical — never deviate)

- **All stored lengths are integer millimetres.** Round to the nearest integer mm at the moment a change is committed to the document (not during a live drag preview).
- **Plan space:** origin at (0,0), **+x to the right, +y downward** (matches SVG). This is deliberate; never flip the y axis in the stored data.
- **Phase 2 mapping to 3D (for reference):** world X = x / 1000, world Z = y / 1000, world Y (up) = height / 1000. 1 Three.js unit = 1 metre.
- Areas are displayed in m² to 2 decimals; lengths are displayed in mm by default.
- Avoid "left/right" when describing sides of a wall: with y pointing down, visual left and right are mirrored compared with maths convention. For wall `a → b` with direction `d = (b − a) / |b − a|`, define the **normal `n = (−d.y, d.x)`**. Refer to sides as `'positive'` (the `+n` side) and `'negative'`.

## 7. The design document (single source of truth)

One design = one JSON document stored in `designs.document` (jsonb). The 2D plan, the 3D model, drawings, cut lists and quotes are all **derived** from it. Never store derived data (wall polygons, room polygons, areas) in it.

```ts
// src/lib/design/schema.ts — schemaVersion 1
type DesignDocument = {
  schemaVersion: 1;
  units: 'mm';
  meta: {
    gridSize: number;               // mm, default 100
    defaultWallThickness: number;   // mm, default 200
    defaultWallHeight: number;      // mm, default 2700
  };
  vertices: Record<VertexId, Vertex>;   // wall endpoints / junctions
  walls: Record<WallId, Wall>;
  openings: Record<OpeningId, Opening>;
  items: [];        // reserved for Phase 3 — must stay an empty array in Phase 1
  electrical: [];   // reserved for Phase 4 — must stay an empty array in Phase 1
};

type Vertex = { id: VertexId; x: number; y: number };            // integer mm
type Wall = {
  id: WallId;
  a: VertexId;            // start vertex
  b: VertexId;            // end vertex
  thickness: number;      // mm, 50..600, centred on the a–b centreline
  height: number;         // mm, 1000..6000
};
type Opening = {
  id: OpeningId;
  wallId: WallId;
  kind: 'door' | 'window';
  offset: number;         // mm from vertex a to the opening's CENTRE, along the wall
  width: number;          // mm
  height: number;         // mm
  sillHeight: number;     // mm from floor; always 0 for doors
  hinge: 'a' | 'b';       // doors: which end the hinge is on. windows: ignored, store 'a'
  swing: 'positive' | 'negative'; // doors: side the leaf opens into. windows: ignored, store 'positive'
};
```

ID formats: `v_` + nanoid(10), `w_` + nanoid(10), `o_` + nanoid(10). Branded TypeScript types (`VertexId`, `WallId`, `OpeningId`).

**Schema evolution:** any change bumps `schemaVersion` and adds a pure migration function `migrateVn_to_Vn+1` in `src/lib/design/migrations.ts`. Documents are always migrated on load.

### Invariants (enforced by `assertDocumentInvariants(doc)` in `src/lib/design/topology/invariants.ts`)

1. Every wall's `a` and `b` exist in `vertices`, and `a !== b`.
2. Wall length ≥ 100 mm.
3. No two walls connect the same unordered vertex pair.
4. No vertex is unreferenced (orphaned vertices are deleted).
5. Every opening's `wallId` exists. Opening fits: `offset − width/2 ≥ 50` and `offset + width/2 ≤ length − 50`.
6. Openings on the same wall do not overlap (touching edges are allowed).
7. `sillHeight + height ≤ wall.height`. Doors have `sillHeight === 0`.
8. Walls never cross mid-span: any crossing is split into a shared vertex (a junction).
9. All coordinates and lengths are integers.

## 8. Database (Supabase)

- `profiles` (id = auth user id, full_name)
- `projects` (a client job: name, client_name, site_address; owned by a user)
- `designs` (belongs to a project; `document jsonb`, `version int` used for optimistic concurrency)
- Row Level Security on every table: a user can only access rows where `owner_id = auth.uid()`. Teams and sharing come in a later phase — do not build them now, but keep `owner_id` on every table so it can be extended.
- All schema changes go through SQL migration files in `supabase/migrations/`. Never change the schema only through the dashboard.

## 9. Visual identity

The audience is professional designers. Aim for the precision of Linear and the calm of a drafting table — **not** a generic SaaS look (no purple gradients, no oversized rounded card grids).

- Canvas: warm paper white `#F7F5F0`, hairline grid `#E4E0D6` (minor) / `#D3CEC1` (major, every 1 m).
- Walls: graphite `#2B2F33` fill. Selection: signal orange `#E8590C`. Hover: `#E8590C` at 40% opacity.
- UI chrome: neutral greys, 1px borders, 6px radius maximum, compact density.
- Type: **IBM Plex Sans** (UI) and **IBM Plex Mono** (all numbers and dimensions), via `next/font/google`.
- All colours as CSS variables in `globals.css`, mapped into the Tailwind theme. No hard-coded hex values in components.
- Accessibility: text contrast ≥ 4.5:1; every icon-only button has an `aria-label` and a tooltip that includes its keyboard shortcut; every input has a visible label; visible focus rings on all interactive elements.

## 10. Definition of done (every phase)

- `npm run typecheck`, `npm run lint`, `npm test` and `npm run build` all pass with zero errors.
- No `console.log` left in committed code (use a `debug` helper or remove it).
- New pure logic has unit tests.
- Finish each phase with a short `docs/phase-XX-report.md`: what was built, files created, known limitations, and anything that deviated from the prompt.
