# PHASE 1A — Foundation: scaffold, auth, projects/designs, design schema, geometry library

> **Read `AGENTS.md` (the project context file) in full before starting.** It defines the stack, units, coordinate system, design-document schema, invariants and conventions this phase must follow exactly.
> Work through the steps in order. Do not start Phase 1B (the editor UI). Stop at the checkpoint and write the report.

---

## 0. Goal of this phase

At the end of 1A:
- A user can sign up, log in and log out.
- They can create, rename and delete **projects** (client jobs), and create, rename, duplicate and delete **designs** inside a project.
- Opening a design shows a placeholder editor page that loads the design document from the database, validates it, and displays a summary.
- A pure, fully unit-tested TypeScript library in `src/lib/design/` implements the schema, geometry and topology operations the editor will use in 1B.

The geometry/topology library is the most important deliverable here. The UI in this phase is intentionally minimal.

---

## 1. Scaffold

1. Create the app in the **current folder** (do not create a nested folder):
   ```bash
   npx create-next-app@14.2 . --typescript --tailwind --eslint --app --src-dir --import-alias "@/*" --use-npm
   ```
   Confirm `package.json` has `next` at `14.2.x` and `react` at `18.x`. If the CLI installed anything else, pin it back.
2. Confirm Tailwind is **3.4.x**. Do not install Tailwind v4.
3. Install dependencies:
   ```bash
   npm i @supabase/ssr @supabase/supabase-js zustand immer zod nanoid server-only
   npm i -D vitest @vitest/coverage-v8 vite-tsconfig-paths prettier
   ```
4. Initialise shadcn/ui with the Tailwind v3-compatible CLI:
   ```bash
   npx shadcn@2.3.0 init
   ```
   Choose: style **New York**, base colour **Neutral**, CSS variables **yes**. Then add:
   ```bash
   npx shadcn@2.3.0 add button input label dialog dropdown-menu sonner card separator tooltip alert-dialog skeleton
   ```
   shadcn generates files with lowercase names (`button.tsx`); keep them.
5. `tsconfig.json`: ensure `"strict": true`, `"noUncheckedIndexedAccess": true`, `"forceConsistentCasingInFileNames": true`.
6. Add scripts to `package.json`:
   ```json
   "typecheck": "tsc --noEmit",
   "test": "vitest run",
   "test:watch": "vitest",
   "format": "prettier --write ."
   ```
7. Create `vitest.config.ts` using `vite-tsconfig-paths` so `@/` imports resolve in tests; environment `node`.
8. Create `.env.local.example` with:
   ```
   NEXT_PUBLIC_SUPABASE_URL=
   NEXT_PUBLIC_SUPABASE_ANON_KEY=
   ```
   Make sure `.env.local` is in `.gitignore`.
9. Save the project context file as `AGENTS.md` at the repo root and `docs/PROJECT_CONTEXT.md` if not already there.

### Casing guard (OneDrive / Windows)
- Every new file and folder name is lowercase kebab-case.
- Before finishing this phase, run a check that no two files in `src/` differ only by case and that every `@/` import path matches the on-disk casing exactly. Write this as `scripts/check-casing.mjs` (Node, no dependencies) and add `"check:casing": "node scripts/check-casing.mjs"` to scripts. It must exit with code 1 and print the offending paths on failure.

---

## 2. Visual foundation

1. Load fonts in `src/app/layout.tsx` with `next/font/google`: `IBM_Plex_Sans` (weights 400, 500, 600) as `--font-sans`, `IBM_Plex_Mono` (400, 500) as `--font-mono`. Apply both variables on `<html>`.
2. In `globals.css`, define these CSS variables on `:root` (keep shadcn's existing variables; add these):
   ```css
   --canvas-bg: 43 23% 95%;        /* #F7F5F0 */
   --grid-minor: 43 18% 87%;       /* #E4E0D6 */
   --grid-major: 43 14% 79%;       /* #D3CEC1 */
   --wall: 210 8% 18%;             /* #2B2F33 */
   --accent-signal: 21 90% 48%;    /* #E8590C */
   ```
   Set shadcn `--radius: 0.375rem` (6px).
3. Map them in `tailwind.config.ts` under `theme.extend.colors` (`canvas`, `grid-minor`, `grid-major`, `wall`, `signal`) using `hsl(var(--x))`. Add `fontFamily.sans` and `fontFamily.mono` pointing at the font variables.
4. `src/lib/brand.ts`: `export const BRAND = { name: 'Planwright', tagline: 'Interior design, drawn precisely.' } as const;`. Use `BRAND.name` everywhere the product name appears.
5. Do not build a dark mode in this phase.

---

## 3. Supabase

### 3.1 Migration
Create `supabase/migrations/0001_init.sql` containing:

```sql
create extension if not exists "pgcrypto";

create table public.profiles (
  id uuid primary key references auth.users(id) on delete cascade,
  full_name text,
  created_at timestamptz not null default now()
);

create table public.projects (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users(id) on delete cascade,
  name text not null check (char_length(name) between 1 and 120),
  client_name text check (client_name is null or char_length(client_name) <= 120),
  site_address text check (site_address is null or char_length(site_address) <= 240),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table public.designs (
  id uuid primary key default gen_random_uuid(),
  project_id uuid not null references public.projects(id) on delete cascade,
  owner_id uuid not null references auth.users(id) on delete cascade,
  name text not null check (char_length(name) between 1 and 120),
  document jsonb not null,
  version integer not null default 1,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create index projects_owner_idx on public.projects(owner_id, updated_at desc);
create index designs_project_idx on public.designs(project_id, updated_at desc);

-- updated_at trigger
create or replace function public.set_updated_at() returns trigger
language plpgsql as $$ begin new.updated_at = now(); return new; end $$;
create trigger projects_updated before update on public.projects
  for each row execute function public.set_updated_at();
create trigger designs_updated before update on public.designs
  for each row execute function public.set_updated_at();

-- profile on signup
create or replace function public.handle_new_user() returns trigger
language plpgsql security definer set search_path = public as $$
begin
  insert into public.profiles (id, full_name)
  values (new.id, new.raw_user_meta_data->>'full_name');
  return new;
end $$;
create trigger on_auth_user_created after insert on auth.users
  for each row execute function public.handle_new_user();

-- RLS
alter table public.profiles enable row level security;
alter table public.projects enable row level security;
alter table public.designs enable row level security;

create policy "own profile" on public.profiles
  for all using (id = auth.uid()) with check (id = auth.uid());
create policy "own projects" on public.projects
  for all using (owner_id = auth.uid()) with check (owner_id = auth.uid());
create policy "own designs" on public.designs
  for all using (owner_id = auth.uid())
  with check (
    owner_id = auth.uid()
    and exists (select 1 from public.projects p
                where p.id = project_id and p.owner_id = auth.uid())
  );
```

Also add a `save_design` Postgres function for **optimistic-concurrency saves** (used in 1B autosave):

```sql
create or replace function public.save_design(
  p_design_id uuid, p_expected_version integer, p_document jsonb
) returns integer
language plpgsql security invoker as $$
declare new_version integer;
begin
  update public.designs
     set document = p_document, version = version + 1
   where id = p_design_id
     and version = p_expected_version
     and owner_id = auth.uid()
  returning version into new_version;
  if new_version is null then
    raise exception 'VERSION_CONFLICT' using errcode = 'P0001';
  end if;
  return new_version;
end $$;
```

Tell me (in the report) to run this migration via the Supabase SQL editor or `supabase db push`, and to disable "Confirm email" in Supabase Auth settings for local development.

### 3.2 Types
Write `src/types/database.ts` by hand to match the migration exactly (Row / Insert / Update types for the three tables and the `save_design` function), in the shape `supabase gen types` produces. Note in the report that it can later be regenerated with `npx supabase gen types typescript`.

### 3.3 Clients
- `src/lib/supabase/server.ts`: `import 'server-only'`; `createSupabaseServerClient()` using `createServerClient` from `@supabase/ssr` with `cookies()` from `next/headers` (`getAll` / `setAll`; wrap `setAll` in try/catch because Server Components cannot set cookies).
- `src/lib/supabase/client.ts`: `'use client'` is NOT needed; export `createSupabaseBrowserClient()` using `createBrowserClient`.
- `src/lib/supabase/middleware.ts`: `updateSession(request)` that refreshes the session and returns the response, following the official `@supabase/ssr` Next.js pattern (call `supabase.auth.getUser()`; never trust `getSession()` on the server).
- Root `middleware.ts`: calls `updateSession`; redirects unauthenticated users hitting `/dashboard`, `/projects/*` or `/designs/*` to `/login?next=<path>`; redirects authenticated users hitting `/login` or `/signup` to `/dashboard`. `config.matcher` excludes `_next/static`, `_next/image`, `favicon.ico` and image files.
- All server-side auth checks use `supabase.auth.getUser()`.

---

## 4. Auth pages

Routes in the `(auth)` route group:

- `/login` — email + password. Server action `signIn` in `src/features/auth/actions.ts` (`'use server'` on line 1). On success, redirect to the `next` query param if it is a **relative path starting with `/`** (reject anything else to prevent open redirects), otherwise `/dashboard`.
- `/signup` — full name, email, password (min 8 chars). Server action `signUp` passes `full_name` in `options.data`.
- `/auth/callback/route.ts` — exchanges the code for a session (`exchangeCodeForSession`) for when email confirmation is turned on later.
- Sign out: server action `signOut`, triggered from the app shell user menu.

Forms:
- Client components `login-form.tsx` / `signup-form.tsx` using `useFormState` and `useFormStatus` from `react-dom` (React 18). **Not** `useActionState`.
- Validate with Zod on the server. Return `{ error?: string; fieldErrors?: Record<string, string[]> }`. Show field errors under each input; show a general error in an inline alert.
- The login page reads `next` via the page's `searchParams` **prop** (a plain object in Next 14), not `useSearchParams`, so no Suspense boundary is needed. If any client component does use `useSearchParams`, it must be wrapped in `<Suspense>`.
- Layout: a centred 400px panel on the canvas background, with the brand name in Plex Mono uppercase above the form and a faint 1 m grid pattern behind it (pure CSS background, no images).

---

## 5. App shell, dashboard and project pages

### 5.1 `(app)/layout.tsx` (Server Component)
- Fetches the user with `getUser()`; redirects to `/login` if missing (defence in depth beyond middleware).
- Left sidebar, 240px: brand name, "Projects" nav link, user menu at the bottom (name, email, Sign out).
- Content area max width 1200px, 32px padding.

### 5.2 `/dashboard`
- Server Component that lists the user's projects ordered by `updated_at desc`: name, client name, number of designs, "Updated 3 days ago" (relative time).
- Display as a **dense table-like list** (rows with 1px dividers), not a card grid.
- "New project" button opens a dialog (client component) → server action `createProject({ name, clientName?, siteAddress? })`.
- Row actions menu: Rename (dialog), Delete (alert dialog that requires typing the project name to confirm; it cascades to designs).
- Empty state: one line of explanation plus the "New project" button.

### 5.3 `/projects/[projectId]`
- `params.projectId` is a plain object property (Next 14). Validate it as a UUID with Zod; call `notFound()` if invalid or the project is not found / not owned.
- Header: project name, client name, site address.
- Lists designs (name, updated time). "New design" → server action `createDesign(projectId, name)` that inserts `createEmptyDocument()` (from `src/lib/design/defaults.ts`) and redirects to `/designs/[designId]`.
- Row actions: Open, Rename, Duplicate (copies the document; name gets the suffix " (copy)"), Delete (alert dialog).

### 5.4 Server actions
In `src/features/projects/actions.ts` and `src/features/designs/actions.ts`:
- `'use server'` on line 1. Every action: Zod-validates input → gets the user with `getUser()` → performs the query (RLS is the final guard, but also filter by `owner_id`) → calls `revalidatePath` for the affected pages → returns `{ ok: true, data } | { ok: false, error: string }`. Never throw to the client for expected errors.
- Mutations that navigate call `redirect()` **outside** any try/catch (`redirect` throws internally).
- Show a `sonner` toast for success and failure.

---

## 6. The design library (`src/lib/design/`) — core deliverable

Pure TypeScript only: **no React, DOM, Next or Supabase imports anywhere under `src/lib/design/`.** Add an ESLint `no-restricted-imports` rule for this folder to enforce it.

### 6.1 `ids.ts`
Branded types `VertexId`, `WallId`, `OpeningId` and generators `newVertexId()`, `newWallId()`, `newOpeningId()` using `nanoid(10)` with the prefixes `v_`, `w_`, `o_`.

### 6.2 `schema.ts`
- Zod schemas exactly matching the `DesignDocument` in `AGENTS.md` §7. Integer constraints use `z.number().int()`. Ranges: wall thickness 50–600, wall height 1000–6000, opening width 300–6000, opening height 300–3000, sill 0–2500, coordinates within ±1,000,000.
- Export the inferred types (`DesignDocument`, `Vertex`, `Wall`, `Opening`).
- `parseDesignDocument(input: unknown): { ok: true; doc: DesignDocument } | { ok: false; issues: string[] }` — runs migrations, then Zod, then `assertDocumentInvariants`.

### 6.3 `defaults.ts`
`DEFAULTS = { gridSize: 100, wallThickness: 200, wallHeight: 2700, doorWidth: 900, doorHeight: 2100, windowWidth: 1200, windowHeight: 1200, windowSill: 900 }`, and `createEmptyDocument(): DesignDocument`.

### 6.4 `migrations.ts`
`migrateDocument(raw: unknown): unknown` — for now, if `schemaVersion` is missing, treat it as v1. Structure it as a chain so v2+ is easy to add.

### 6.5 `geometry/`
Small pure functions, each in a focused file:
- `vec.ts`: `add, sub, scale, dot, cross, length, normalize, distance, lerp, rotate90 (−y, x)`.
- `segment.ts`: `closestPointOnSegment`, `distancePointToSegment`, `projectParam` (t along a segment, clamped option), `segmentIntersection` (returns the point and t-values, or null; handles parallel and collinear-overlap cases explicitly).
- `snap.ts`: `snapToGrid(p, grid)`, `snapAngle(from, to, stepDeg = 15)` — keeps the length and rounds the angle.
- `polygon.ts`: `signedArea` (shoelace), `area`, `centroid`, `pointInPolygon` (ray casting).
- `wall-outline.ts`: **compute each wall's outline polygon with mitred joins.**
  - At a vertex with exactly 2 walls: offset lines on each side intersect; use that intersection as the corner (mitre). If the angle between the walls is under 15° or the mitre point is more than 5× the thickness from the vertex, fall back to a butt join (square end).
  - At a vertex with 3+ walls (T-junctions, crosses): sort the connected walls by angle around the vertex and intersect each wall's side line with its angular neighbour's facing side line.
  - At a vertex with 1 wall (free end): square end.
  - Walls of different thicknesses must join without gaps.
  - Output: `Map<WallId, Vec2[]>` (polygon per wall, in mm, not rounded — this is display/derived data).
- Use an epsilon of `1e-6` for floating-point comparisons in geometry; coordinates stored in the document are integers.

### 6.6 `topology/`
Every operation is a **pure function `(doc, args) => { doc: DesignDocument; ...extra }`** that returns a new document and never mutates its input (use `immer`'s `produce` internally if you like). Every operation ends by calling `normalizeDocument` and, in development and tests, `assertDocumentInvariants`.

- `add-wall.ts` — `addWall(doc, { from: Vec2 | VertexId, to: Vec2 | VertexId, thickness?, height? })`:
  - Reuses an existing vertex when an endpoint is within **1 mm** of it.
  - If an endpoint lands on an existing wall's centreline (within 1 mm, not at its ends), **splits** that wall at that point (T-junction).
  - If the new wall crosses existing walls mid-span, splits both at each intersection (invariant 8).
  - Rejects walls shorter than 100 mm (return `{ doc, error: 'TOO_SHORT' }`, unchanged doc).
  - Rejects a duplicate of an existing wall.
- `split-wall.ts` — `splitWall(doc, wallId, point)`: creates a vertex and two walls inheriting thickness/height; **reassigns openings** to whichever new wall contains their centre, recomputing `offset`; if an opening would straddle the split point, refuse the split with `error: 'OPENING_IN_THE_WAY'`.
- `move-vertex.ts` — `moveVertex(doc, vertexId, to)`: moves it; walls follow. After the move, if a wall becomes shorter than 100 mm, reject. Clamp openings: if an opening no longer fits, reject with `error: 'OPENING_DOES_NOT_FIT'` (never silently delete user data). If the vertex lands within 1 mm of another vertex, merge them.
- `move-wall.ts` — `moveWall(doc, wallId, delta)`: translates both endpoints (connected walls stretch).
- `set-wall-length.ts` — `setWallLength(doc, wallId, lengthMm, anchor: 'a' | 'b')`: keeps the anchor vertex fixed, moves the other along the wall direction.
- `delete-wall.ts` — removes the wall and its openings; removes now-orphaned vertices; if a vertex is left joining exactly 2 collinear walls of equal thickness/height, merges them back into one wall (re-mapping openings).
- `openings.ts` — `addOpening`, `updateOpening`, `deleteOpening`, plus `findOpeningPlacement(doc, wallId, desiredOffset, width)` that clamps the offset to the nearest valid position or returns null if none fits.
- `rooms.ts` — `detectRooms(doc): Room[]` where `Room = { id: string; polygon: Vec2[]; areaMm2: number; perimeterMm: number; label: string }`:
  - Build a planar graph from wall centrelines; walk faces using the "next edge by smallest clockwise turn" rule; discard the outer unbounded face (the one with the largest absolute area / opposite winding).
  - Room area is computed from the **inner face of the walls** (centreline polygon inset by half the thickness of each bounding wall) — use the wall-outline geometry, not the raw centreline polygon. If that is too complex to get robust in this phase, compute centreline area and clearly document it as a known limitation in the report, but structure the code so the inset can be added later.
  - `id` is a stable hash of the sorted wall IDs bounding the face. `label` defaults to `Room 1`, `Room 2`… in order of centroid (top-to-bottom, then left-to-right).
  - Rooms are derived only — never stored.
- `normalize.ts` — rounds coordinates to integers, removes orphan vertices, merges vertices within 1 mm.
- `invariants.ts` — `assertDocumentInvariants(doc)` checking all 9 invariants in `AGENTS.md` §7; throws an `InvariantError` listing every violation.

### 6.7 Tests (`*.test.ts` next to each file)
At minimum:
- vec / segment intersection (crossing, T-touching, parallel, collinear overlap, no intersection).
- Mitre joins: L-corner of 2 walls (outline corners exactly at the expected points for 200 mm walls); T-junction; 4-way cross; two walls of different thicknesses meeting; near-parallel walls falling back to butt joins.
- `addWall`: snapping to an existing vertex; T-split; crossing split (one new wall crossing two existing walls → correct number of walls and vertices); too-short rejection; duplicate rejection.
- `splitWall` with an opening on each side (offsets recomputed correctly) and with an opening straddling the point (refused).
- `deleteWall` merging collinear walls back together.
- `detectRooms`: a single 4000 × 3000 rectangle → 1 room; a rectangle split by an internal wall → 2 rooms; an L-shaped room; an open (unclosed) set of walls → 0 rooms.
- Invariants: each of the 9 invariants has a test with a document that violates it.
- A **property-style test**: generate 200 random sequences of add/move/delete operations with a seeded PRNG (no extra dependency); after every step, `assertDocumentInvariants` must pass or the operation must have returned an error with the document unchanged.

Target ≥ 90% line coverage for `src/lib/design/` (`vitest run --coverage`).

---

## 7. Placeholder editor page

`(editor)/designs/[designId]/page.tsx` (Server Component, full screen, no app shell):
- Validates the UUID; loads the design (and its project name for the breadcrumb); `notFound()` if missing.
- Runs `parseDesignDocument`. If it fails, render a clear error panel listing the issues (do not crash).
- Renders a top bar (back arrow to the project, project name / design name breadcrumb) and a body that says "Editor coming in Phase 1B" with a summary: vertex/wall/opening counts and `schemaVersion`.
- A dev-only button "Load sample plan" (only rendered when `process.env.NODE_ENV === 'development'`) calls a server action that replaces the document with a sample built **using the topology functions** (a 6000 × 4500 mm two-room plan with one internal wall, one door and two windows) and saves it via `save_design`. This proves the library works end to end.

---

## 8. Edge cases and error states to handle

- Supabase env vars missing → a clear startup error message naming the missing variable (check in `src/lib/supabase/env.ts`).
- Session expires while on a page → the next action returns an auth error; show a toast "Your session expired — please log in again" and redirect to `/login?next=...`.
- Deleting a project with designs → the confirm dialog states how many designs will also be deleted.
- Non-UUID route params → 404, not a 500.
- Another user's project or design ID → 404 (never reveal that it exists).
- Network failure in any action → toast with a retry suggestion; forms keep their entered values.

---

## 9. Checkpoint — Definition of done for 1A

Verify every item and report its result:

1. `npm run typecheck`, `npm run lint`, `npm test`, `npm run check:casing` and `npm run build` all pass with zero errors.
2. Coverage of `src/lib/design/` is ≥ 90% lines.
3. `grep -r "from 'react'\|from \"react\"\|@supabase\|next/" src/lib/design` returns nothing.
4. Manual flow works: sign up → land on empty dashboard → create a project → create a design → land on the placeholder editor showing 0 walls → click "Load sample plan" → page shows the expected counts (state the numbers) → back to project → duplicate, rename and delete designs → delete the project.
5. With two different accounts, user B cannot see or open user A's projects or designs by URL (returns 404).
6. `package.json` shows Next 14.2.x, React 18.x, Tailwind 3.4.x.
7. All file and folder names under `src/` are lowercase kebab-case (except Next.js special files, which are already lowercase).
8. Write `docs/phase-1a-report.md` with: files created (tree), test count and coverage, the Supabase steps I must run, any deviation from this prompt and why, and known limitations (especially around room-area insetting and mitre edge cases).

**Stop here. Do not start the 2D editor.**
