-- Who can see and change what, checked as each role. Run after the migrations (and, on plain
-- PostgreSQL, after local-shim.sql): psql -v ON_ERROR_STOP=1 -f … Any failed check raises.
\set ON_ERROR_STOP on
\pset tuples_only on
\pset format unaligned

insert into auth.users (id, email) values
  ('11111111-1111-1111-1111-111111111111', 'designer@example.test'),
  ('22222222-2222-2222-2222-222222222222', 'other@example.test');

create or replace function pg_temp.as_user(u text) returns void language plpgsql as $$
begin
  perform set_config('request.jwt.claims', json_build_object('sub', u, 'role', 'authenticated')::text, false);
  execute 'set role authenticated';
end $$;

create or replace function pg_temp.expect(ok boolean, what text) returns void language plpgsql as $$
begin
  if not ok then raise exception 'FAILED: %', what; end if;
  raise notice 'ok: %', what;
end $$;

-- The designer makes a project and saves two versions.
select pg_temp.as_user('11111111-1111-1111-1111-111111111111');
insert into public.projects (id, name) values ('aaaaaaaa-0000-0000-0000-000000000001', 'Wanjiku kitchen');
select pg_temp.expect(public.save_version('aaaaaaaa-0000-0000-0000-000000000001', '{"schemaVersion": 5, "walls": {}}', 'first') = 1, 'first save is version 1');
select pg_temp.expect(public.save_version('aaaaaaaa-0000-0000-0000-000000000001', '{"schemaVersion": 5, "walls": {"w1": {}}}', 'walls') = 2, 'second save is version 2');
select pg_temp.expect((select latest_version from public.projects) = 2, 'the project knows its latest version');
select pg_temp.expect((select count(*) from public.project_versions) = 2, 'both versions are kept');

-- Versions cannot be changed, latest_version cannot be moved by hand, and junk is not a design.
do $$ begin
  update public.project_versions set note = 'changed';
  if found then raise exception 'FAILED: a version was changed'; end if;
exception when insufficient_privilege then null; end $$;
do $$ begin
  update public.projects set latest_version = 99;
  raise exception 'FAILED: latest_version moved by hand';
exception when insufficient_privilege then null; end $$;
do $$ begin
  perform public.save_version('aaaaaaaa-0000-0000-0000-000000000001', '[1, 2]', 'junk');
  raise exception 'FAILED: junk saved';
exception when check_violation then null; end $$;
select pg_temp.expect((select latest_version from public.projects) = 2, 'refused saves leave the latest version alone');

-- A share link for the latest version, and one revoked.
insert into public.shares (token, project_id, label) values (repeat('ab', 24), 'aaaaaaaa-0000-0000-0000-000000000001', 'client');
insert into public.shares (token, project_id, revoked_at) values (repeat('cd', 24), 'aaaaaaaa-0000-0000-0000-000000000001', now());
insert into public.shares (project_id, version) values ('aaaaaaaa-0000-0000-0000-000000000001', 1);
select pg_temp.expect((select count(*) from public.shares where token ~ '^[0-9a-f]{48}$') = 3, 'tokens are 48 hex characters');

-- Another designer sees nothing and cannot save into it or share it.
reset role;
select pg_temp.as_user('22222222-2222-2222-2222-222222222222');
select pg_temp.expect((select count(*) from public.projects) = 0, 'another designer sees no projects');
select pg_temp.expect((select count(*) from public.project_versions) = 0, 'another designer sees no versions');
select pg_temp.expect((select count(*) from public.shares) = 0, 'another designer sees no shares');
do $$ begin
  perform public.save_version('aaaaaaaa-0000-0000-0000-000000000001', '{"schemaVersion": 5}', 'sneaky');
  raise exception 'FAILED: saved into someone else''s project';
exception when no_data_found then null; end $$;
do $$ begin
  insert into public.shares (project_id) values ('aaaaaaaa-0000-0000-0000-000000000001');
  raise exception 'FAILED: shared someone else''s project';
exception when insufficient_privilege then null; end $$;
do $$ begin
  insert into public.project_versions (project_id, version, document) values ('aaaaaaaa-0000-0000-0000-000000000001', 9, '{"schemaVersion": 5}');
  raise exception 'FAILED: wrote a version into someone else''s project';
exception when insufficient_privilege then null; end $$;
do $$ declare n integer; begin
  update public.projects set name = 'mine now';
  get diagnostics n = row_count;
  perform pg_temp.expect(n = 0, 'another designer cannot rename it');
  delete from public.projects;
  get diagnostics n = row_count;
  perform pg_temp.expect(n = 0, 'another designer cannot delete it');
end $$;

-- Anyone with the link (anon) gets that design and nothing else.
reset role;
select set_config('request.jwt.claims', '{"role": "anon"}', false);
set role anon;
select pg_temp.expect((public.shared_design(repeat('ab', 24)) ->> 'version')::int = 2, 'a link shows the latest version');
select pg_temp.expect(public.shared_design(repeat('ab', 24)) -> 'document' -> 'walls' ? 'w1', 'with its document');
select pg_temp.expect(public.shared_design(repeat('ab', 24)) ->> 'name' = 'Wanjiku kitchen', 'and its name');
select pg_temp.expect(not (public.shared_design(repeat('ab', 24)) ? 'owner'), 'but not who owns it');
select pg_temp.expect(public.shared_design(repeat('cd', 24)) is null, 'a revoked link shows nothing');
select pg_temp.expect(public.shared_design(repeat('ef', 24)) is null, 'an unknown link shows nothing');
select pg_temp.expect(public.shared_design('x'' or 1=1 --') is null, 'a malformed token shows nothing');
do $$ begin
  perform 1 from public.projects;
  raise exception 'FAILED: anon read projects';
exception when insufficient_privilege then null; end $$;
do $$ begin
  perform 1 from public.shares;
  raise exception 'FAILED: anon listed share tokens';
exception when insufficient_privilege then null; end $$;
do $$ begin
  perform public.save_version('aaaaaaaa-0000-0000-0000-000000000001', '{"schemaVersion": 5}', 'anon');
  raise exception 'FAILED: anon saved';
exception when insufficient_privilege then null; end $$;

-- A link fixed to version 1 keeps showing version 1.
reset role;
select pg_temp.expect(
  (select (public.shared_design(token) ->> 'version')::int from public.shares where version = 1) = 1,
  'a link to version 1 shows version 1');

-- Only the owner can revoke a link, and a revoked link stops working.
select pg_temp.as_user('22222222-2222-2222-2222-222222222222');
select pg_temp.expect(not public.revoke_share(repeat('ab', 24)), 'another designer cannot revoke a link');
reset role;
select pg_temp.as_user('11111111-1111-1111-1111-111111111111');
select pg_temp.expect(public.revoke_share(repeat('ab', 24)), 'the owner revokes a link');
reset role;
select pg_temp.expect(public.shared_design(repeat('ab', 24)) is null, 'a revoked link shows nothing any more');

-- Deleting the project takes its versions and links with it.
select pg_temp.as_user('11111111-1111-1111-1111-111111111111');
delete from public.projects where id = 'aaaaaaaa-0000-0000-0000-000000000001';
reset role;
select pg_temp.expect((select count(*) from public.project_versions) = 0 and (select count(*) from public.shares) = 0, 'deleting a project removes its versions and links');
