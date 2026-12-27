-- Planwright stage 8: designs in the cloud, their version history, and read-only share links.
--
-- A project belongs to one designer (auth.users). Every save is a new, unchangeable version; the
-- project records the latest. A share is a long random token that lets anyone holding it read one
-- project's design (the latest version, or a fixed one) and nothing else: through the
-- `shared_design` function only, never the tables.

create extension if not exists pgcrypto with schema extensions;

create table public.projects (
  id uuid primary key default gen_random_uuid(),
  owner uuid not null default auth.uid() references auth.users (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 120),
  latest_version integer not null default 0 check (latest_version >= 0),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
create index projects_owner_idx on public.projects (owner, updated_at desc);

create table public.project_versions (
  project_id uuid not null references public.projects (id) on delete cascade,
  version integer not null check (version > 0),
  document jsonb not null,
  note text not null default '' check (char_length(note) <= 500),
  created_at timestamptz not null default now(),
  created_by uuid not null default auth.uid(),
  primary key (project_id, version),
  -- A design with thousands of walls is a few MB; refuse anything far beyond that.
  constraint document_is_a_design check (jsonb_typeof(document) = 'object' and document ? 'schemaVersion'),
  constraint document_size check (pg_column_size(document) <= 16 * 1024 * 1024)
);

create table public.shares (
  token text primary key default encode(extensions.gen_random_bytes(24), 'hex'),
  project_id uuid not null references public.projects (id) on delete cascade,
  -- Null: whatever is latest when the link is opened.
  version integer check (version is null or version > 0),
  label text not null default '' check (char_length(label) <= 120),
  created_at timestamptz not null default now(),
  expires_at timestamptz,
  revoked_at timestamptz,
  constraint token_shape check (token ~ '^[0-9a-f]{48}$')
);
create index shares_project_idx on public.shares (project_id);

alter table public.projects enable row level security;
alter table public.project_versions enable row level security;
alter table public.shares enable row level security;

-- Projects: the owner only.
create policy projects_owner_select on public.projects for select to authenticated using (owner = (select auth.uid()));
create policy projects_owner_insert on public.projects for insert to authenticated with check (owner = (select auth.uid()));
create policy projects_owner_update on public.projects for update to authenticated using (owner = (select auth.uid())) with check (owner = (select auth.uid()));
create policy projects_owner_delete on public.projects for delete to authenticated using (owner = (select auth.uid()));

-- Versions: read and add through the owner's projects; never changed or removed one by one.
create policy versions_owner_select on public.project_versions for select to authenticated
  using (exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())));
create policy versions_owner_insert on public.project_versions for insert to authenticated
  with check (created_by = (select auth.uid())
              and exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())));

-- Shares: the owner makes, lists and revokes them.
create policy shares_owner_select on public.shares for select to authenticated
  using (exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())));
create policy shares_owner_insert on public.shares for insert to authenticated
  with check (exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())));
create policy shares_owner_update on public.shares for update to authenticated
  using (exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())))
  with check (exists (select 1 from public.projects p where p.id = project_id and p.owner = (select auth.uid())));

revoke all on public.projects, public.project_versions, public.shares from anon, authenticated;
grant select, insert, delete on public.projects to authenticated;
grant update (name, updated_at) on public.projects to authenticated;
grant select, insert on public.project_versions to authenticated;
grant select, insert on public.shares to authenticated;
grant update (revoked_at, label, expires_at) on public.shares to authenticated;

-- Saves a new version and returns its number. Runs with the table owner's rights (so the
-- designer cannot move `latest_version` any other way) but checks the caller owns the project
-- first. The row lock on the project makes two saves at once number themselves in turn.
create or replace function public.save_version(p_project uuid, p_document jsonb, p_note text default '')
returns integer
language plpgsql
security definer
set search_path = ''
as $$
declare
  v integer;
  me uuid := (select auth.uid());
begin
  if me is null then
    raise exception 'sign in to save' using errcode = '42501';
  end if;
  update public.projects
     set latest_version = latest_version + 1, updated_at = now()
   where id = p_project and owner = me
  returning latest_version into v;
  if v is null then
    raise exception 'there is no such project' using errcode = 'P0002';
  end if;
  insert into public.project_versions (project_id, version, document, note, created_by)
  values (p_project, v, p_document, coalesce(p_note, ''), me);
  return v;
end;
$$;

revoke all on function public.save_version(uuid, jsonb, text) from public, anon;
grant execute on function public.save_version(uuid, jsonb, text) to authenticated;

-- The one way into a shared design: a valid, unrevoked, unexpired token. Returns the project's
-- name and one version's document, nothing else (no owner, no other versions, no other projects).
create or replace function public.shared_design(p_token text)
returns jsonb
language sql
stable
security definer
set search_path = ''
as $$
  select jsonb_build_object(
           'name', p.name,
           'version', v.version,
           'savedAt', v.created_at,
           'document', v.document)
    from public.shares s
    join public.projects p on p.id = s.project_id
    join public.project_versions v
      on v.project_id = s.project_id and v.version = coalesce(s.version, p.latest_version)
   where p_token ~ '^[0-9a-f]{48}$'
     and s.token = p_token
     and s.revoked_at is null
     and (s.expires_at is null or s.expires_at > now());
$$;

revoke all on function public.shared_design(text) from public;
grant execute on function public.shared_design(text) to anon, authenticated;

-- Revokes a link now (the server's clock, not the app's). Runs as the caller: only the owner's
-- links can be revoked.
create or replace function public.revoke_share(p_token text)
returns boolean
language sql
security invoker
set search_path = ''
as $$
  with r as (
    update public.shares set revoked_at = now()
     where token = p_token and revoked_at is null
    returning 1)
  select exists (select 1 from r);
$$;

revoke all on function public.revoke_share(text) from public, anon;
grant execute on function public.revoke_share(text) to authenticated;
