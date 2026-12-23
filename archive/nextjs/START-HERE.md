# START HERE — Interior Design 3D Tool (Planwright)

Run these in order. Don't hand Antigravity the next file until the previous checkpoint passes.

## Files
| File | What it is | Where it goes |
|---|---|---|
| `AGENTS.md` | Rules for the whole project: stack, units, data schema, conventions | Repo root as `AGENTS.md` (already there) |
| `prompts/01A-foundation.md` | Phase 1A prompt: scaffold, auth, projects, geometry library | Paste into Antigravity |
| `prompts/01B-floor-plan-editor.md` | Phase 1B prompt: the 2D editor | Paste after 1A passes |

## Before you start (≈15 min)
1. Create an empty folder. **Keep it outside OneDrive** (e.g. `C:\dev\planwright`) — OneDrive sync plus thousands of `node_modules` files is slow and caused your earlier casing bug. Push to GitHub for backup instead.
2. Create a new Supabase project. Copy the Project URL and anon key.
3. In Supabase → Authentication → Providers → Email: turn **off** "Confirm email" for development.
4. Put `AGENTS.md` (the project context) in the folder.

## Phase 1A
1. Open the folder in Antigravity. Paste the whole of `prompts/01A-foundation.md` and tell it: *"Read AGENTS.md first, then execute this prompt."*
2. When it asks for env values, create `.env.local` from `.env.local.example`.
3. Run the migration in Supabase → SQL Editor (paste `supabase/migrations/0001_init.sql`).
4. Check every item in the 1A checkpoint yourself. The most important: **tests pass and "Load sample plan" works.** If the geometry tests are weak, the editor will be buggy — push back before moving on.

## Phase 1B
1. Same chat or a fresh one: paste `prompts/01B-floor-plan-editor.md`, saying *"Read AGENTS.md and docs/phase-1a-report.md first."*
2. Run scenarios A–D from the 1B checkpoint by hand. Scenario B (the internal wall creating 2 rooms) is the real test.

## When something breaks
Tell Antigravity the exact checkpoint item that failed and paste the error. Don't let it "simplify" the geometry library to make tests pass — ask it to fix the code, not weaken the test.

## Next
After 1B passes, send `docs/phase-1b-report.md` and Phase 2 (3D view) gets written against what actually got built.
