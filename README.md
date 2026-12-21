# planwright

A browser-based interior design tool for professional interior designers: draw a floor plan in millimetres, see it in 3D, place parametric cabinets and furniture, and export plans, elevations, electrical layouts, renders, quotes and a cut list. AI features come later (text-to-layout, renders, floor-plan import, electrical suggestions). The reference products are OPPEIN's design software, Coohom and 2020 Design.

**Status: planning.** There is no application code yet. This repo holds the build plan as phase prompts for an agentic coding tool. Each phase ends with a checkpoint that must pass before the next one starts.

| File | What it is |
|---|---|
| [`START-HERE.md`](START-HERE.md) | How to run the phases, in order |
| [`AGENTS.md`](AGENTS.md) | Project rules: stack, units (integer millimetres, +y down), the design document schema, its 9 invariants, database, visual identity |
| [`prompts/01A-foundation.md`](prompts/01A-foundation.md) | Phase 1A: Next.js 14 scaffold, Supabase auth, projects and designs, and the pure geometry and topology library with tests |
| [`prompts/01B-floor-plan-editor.md`](prompts/01B-floor-plan-editor.md) | Phase 1B: the 2D floor-plan editor (walls, doors, windows, snapping, dimensions, rooms, undo, autosave) |

## Phases

| Phase | Scope |
|---|---|
| 1A | Scaffold, auth, projects and designs, design document schema, geometry library |
| 1B | 2D floor-plan editor |
| 2 | 3D view (React Three Fiber) |
| 3 | Catalogue and parametric cabinets and furniture, materials |
| 4 | Drawings (plan, elevations, electrical), PDF and DXF export |
| 5 | Cut list, bill of materials, quote |
| 6 | AI services (Python FastAPI) |

Stack: Next.js 14 (App Router), React 18, TypeScript, Tailwind 3, shadcn/ui, Supabase, Zustand, Zod, Vitest, Vercel.
