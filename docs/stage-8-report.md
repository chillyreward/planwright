# Stage 8 report: accounts, sharing and release

**Checkpoint (from the plan):** a designer works on the desktop, the client opens the link on a phone and walks through the kitchen.

## What was built

### The database (`supabase/`)
- `migrations/20261227000001_projects_versions_shares.sql`: **projects** (one owner each), **project_versions** (every save is a new version that is never changed; a design must look like one and stay under 16 MB), **shares** (a 48-character random token per link; fixed to a version or always the latest; can expire or be withdrawn).
- Row-level security on every table: a designer sees and changes only their own projects, versions and links. `save_version` numbers saves in turn and is the only way `latest_version` moves. `revoke_share` withdraws a link at the server's time. `shared_design(token)` is the **only** thing anyone without an account can call: it returns one design's name, version number and document for a valid, unwithdrawn, unexpired token, and nothing else (no owner, no other versions, no tables).
- `tests/rls-scenarios.sql`: 34 checks run as each role (designer, another designer, anyone with a link): isolation, immutability, junk refused, links shown, withdrawn and unknown and malformed links refused, cascade on delete. `tests/run-local.sh` runs them on a throwaway PostgreSQL; CI runs them in the new `database rules` job.

### Cloud in the app (`pw-ui/src/cloud.rs`, **Cloud** menu)
Sign in or make an account (email and password), **Save to cloud** (a new version with an optional note; the first save names the project), **Open from cloud**, **Version history** (open any version; the next save makes it the newest, so restoring never loses anything), **Share walkthrough link** (make, copy, withdraw), **Settings** (project address, publishable key, web address), **Sign out**. The title shows *Project · v3 in the cloud*. An expired sign-in is refreshed and the request repeated once. A design from the cloud opens through the engine like a file (checked and repaired the same way), after the usual question if there are unsaved changes. The cloud address and key come from the build (`PLANWRIGHT_SUPABASE_URL`, `PLANWRIGHT_SUPABASE_KEY`, `PLANWRIGHT_WEB_URL`), the desktop's environment, or Settings; nothing is committed.

### The share link (`?share=<token>`)
The web build opens a link in a **view-only walkthrough**: the design only, in 3D, walking from the start; the client stands in the room with the most cabinets, facing them. An on-screen stick (bottom left) walks on phones and tablets (it appears with the first touch, and always in a shared walkthrough); dragging anywhere else looks around; "Go to room…" jumps between rooms; Orbit shows the whole flat. Nothing is kept in the client's browser. `planwright --share <token>` opens the same view on the desktop.

### Installers (`.github/workflows/release.yml`, `apps/planwright/Cargo.toml`)
cargo-packager builds a Windows setup (.exe, per-user), a macOS .dmg, and Linux .deb and AppImage, with an app icon (a placeholder mark, like the name) and `.planwright` files opening in the app. On a version tag the files go to a **draft** GitHub release with checksums; nothing is published by itself. Signing runs when the certificates are in the repository's secrets (Windows signtool; Apple signing and notarisation); without them the installers are built unsigned. The window now has its icon.

### The web build on Vercel
Unchanged build (`scripts/vercel-build.sh`); it now reads the three cloud settings from Vercel's environment variables, and the page has an icon. Setting those, and promoting to production, are your steps: `docs/cloud-setup.md`.

## How the checkpoint was verified

There is no Supabase project yet (that needs your account), so the whole flow ran against `supabase/tests/mock_backend.py`: Supabase's auth and REST calls answered by a local PostgreSQL with **the real migrations and rules**, every query run as the signed-in designer or as anyone-with-a-link.

| Step | Evidence |
|---|---|
| A designer works on the desktop | Desktop app: signed in, saved the example flat as *Wanjiku kitchen* v1 ("First layout"), changed it, saved v2 ("Lower ceiling on the window wall"); the history lists both; opening v1 brought the old wall height back (checked through the control channel). |
| … shares a link | *Make a link* gave `http://127.0.0.1:8080/?share=<48 hex>`; the token is in `shares`, owned through the project. |
| The client opens it on a phone and walks through the kitchen | A second app, opened with that link's token in a 390 × 844 window (a phone's size), showed *Wanjiku kitchen · version 2 · view only*, standing in the kitchen facing the units; dragging the stick walked toward them (below). |
| Nobody else gets in | The 34 database checks (`supabase/tests/rls-scenarios.sql`), in CI. |
| The web build | CI's web job builds it (with the `?share=` reader); not built here (no WebAssembly target in this environment). |

**Tests added:** 34 database checks, 2 pw-ui tests (cloud settings and error reading). `cargo xtask ci` passes; the .deb was built here with cargo-packager and inspected.

![Cloud menu, signed in](img/stage8-cloud-menu.png)

![Version history](img/stage8-history.png)

![Share a walkthrough](img/stage8-share.png)

![The link at phone size: arriving, then walking with the stick](img/stage8-phone-walkthrough.png)

## Known gaps

- **Not yet run on Supabase itself or on a real phone.** Both need your project (and the Vercel variables) first: `docs/cloud-setup.md`. The phone check here was the desktop viewer at a phone's size with the mouse standing in for a thumb; the web viewer is the same code, built by CI, but has not been opened on a phone browser.
- Email and password only; no "forgot password", no Google sign-in. The refresh token is kept in the app's own storage (a file on the desktop, local storage in the browser) until Sign out.
- No teams or shared editing: a project has one owner. Links show the design, not the quote or drawings.
- Saving is by hand (Save to cloud); autosave still goes to the computer, not the cloud. Two computers saving the same project both succeed as consecutive versions; there is no merge.
- Installers are unsigned until certificates are added, and only the Linux .deb was built here; the Windows, macOS and AppImage builds run in the Release workflow.
