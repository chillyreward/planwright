#!/usr/bin/env bash
# Runs the RLS scenarios on a throwaway local PostgreSQL (no Supabase needed).
# Usage: supabase/tests/run-local.sh   (needs PostgreSQL 15+ binaries on PATH or in /usr/lib/postgresql)
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
bin="$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -1 || true)"
export PATH="${bin:+$bin:}$PATH"
dir="$(mktemp -d)"
trap 'pg_ctl -D "$dir/data" -m fast stop >/dev/null 2>&1 || true; rm -rf "$dir"' EXIT
initdb -D "$dir/data" -U postgres -A trust >/dev/null
pg_ctl -D "$dir/data" -o "-k $dir -c listen_addresses=''" -l "$dir/log" -w start >/dev/null
psql=(psql -h "$dir" -U postgres -d postgres -q -v ON_ERROR_STOP=1)
"${psql[@]}" -f "$here/tests/local-shim.sql"
for m in "$here"/migrations/*.sql; do "${psql[@]}" -f "$m"; done
"${psql[@]}" -f "$here/tests/rls-scenarios.sql" 2>&1 | sed -e "s/.*NOTICE:  //"
echo "rls scenarios passed"
