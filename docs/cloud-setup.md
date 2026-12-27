# Setting up the cloud, the share links and the installers

Everything in the code is ready; these steps need your accounts. Nothing here is a secret that
goes into the repository: the Supabase address and publishable key are public by design (the
database rules keep data safe), but they are set in the services' settings, never committed.

## 1. Supabase (projects, version history, share links)

1. Create a Supabase project (free tier is enough to start).
2. Run the SQL in `supabase/migrations/` in order: in the dashboard's SQL editor, or with the
   Supabase CLI (`supabase link`, then `supabase db push`).
3. **Authentication › Providers › Email**: on. Decide whether new accounts must confirm their
   email (recommended). Under **URL configuration**, set the site URL to the web app's address.
4. **Project settings › API**: copy the project URL and the publishable (anon) key.
5. Check the rules on your project: the scenarios in `supabase/tests/rls-scenarios.sql` run
   against a plain PostgreSQL in CI (`supabase/tests/run-local.sh`); on Supabase you can run the
   same checks from the SQL editor after `local-shim.sql` is left out.

## 2. The web app on Vercel (where share links open)

1. In the Vercel project's **Environment variables**, add for Production (and Preview if you want
   links to work on previews):
   - `PLANWRIGHT_SUPABASE_URL`: the project URL
   - `PLANWRIGHT_SUPABASE_KEY`: the publishable key
   - `PLANWRIGHT_WEB_URL`: the web app's own address (for example its production domain)
2. Redeploy. They are read when the web app is built (`scripts/vercel-build.sh`).
3. Promote to production only when you are happy with the preview.

A share link is `<web address>/?share=<48 hex characters>`; it opens a view-only walkthrough with
an on-screen stick for walking on phones, and keeps nothing in the client's browser.

## 3. The desktop app

- Repository **variables** (Settings › Secrets and variables › Actions › Variables) with the same
  three names make every installer connect to your project. Without them, designers type the
  address and key under **Cloud › Settings**.
- Installers: push a tag such as `v0.2.0`, or run the **Release** workflow by hand. It builds a
  Windows setup (.exe), a macOS .dmg and Linux .deb / AppImage, and attaches them to a **draft**
  release for you to check and publish.
- **Signing** (optional; without it Windows SmartScreen and macOS Gatekeeper warn on first start):
  - Windows: buy a code-signing certificate, export it as .pfx, and add repository secrets
    `WINDOWS_CERTIFICATE` (base64 of the .pfx) and `WINDOWS_CERTIFICATE_PASSWORD`.
  - macOS: an Apple Developer account; secrets `APPLE_CERTIFICATE` (base64 .p12),
    `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, and for notarisation `APPLE_ID`,
    `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`.

## 4. Trying it all without Supabase

`supabase/tests/mock_backend.py` stands in for Supabase's auth and REST calls on a local
PostgreSQL with the real migrations and rules (see its header). Start the desktop app with
`PLANWRIGHT_SUPABASE_URL=http://127.0.0.1:54321 PLANWRIGHT_SUPABASE_KEY=local-test-publishable-key`,
and open a link's walkthrough with `planwright --share <token>`. Only for testing.
