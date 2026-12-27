"""A stand-in for Supabase's auth and REST APIs, for local end-to-end checks of the app's cloud
features without a Supabase project. It serves only the calls the app makes, and runs every one as
the signed-in designer (role `authenticated` with their id in the JWT claims) or as `anon` on a
real PostgreSQL that has the repository's migrations, so the row-level security being exercised is
the real one.

    python supabase/tests/mock_backend.py --dsn "host=/tmp/pgsock dbname=postgres user=postgres" --port 54321

Never use it for anything but testing: passwords are kept in memory, tokens are opaque strings.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import secrets
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

import psycopg

USERS: dict[str, tuple[str, str]] = {}  # email → (id, password hash)
ACCESS: dict[str, str] = {}  # token → user id
REFRESH: dict[str, str] = {}
KEY = "local-test-publishable-key"


def run(dsn: str, user: str | None, sql: str, args: tuple = ()) -> list[tuple]:
    with psycopg.connect(dsn, autocommit=False) as c:
        claims = json.dumps({"sub": user, "role": "authenticated"} if user else {"role": "anon"})
        c.execute("select set_config('request.jwt.claims', %s, true)", (claims,))
        c.execute("set local role " + ("authenticated" if user else "anon"))
        cur = c.execute(sql, args)
        rows = cur.fetchall() if cur.description else []
        c.commit()
        return rows


class Handler(BaseHTTPRequestHandler):
    dsn = ""

    def _send(self, code: int, body: object) -> None:
        data = json.dumps(body, default=str).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _body(self) -> dict:
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"{}")

    def _user(self) -> str | None:
        auth = self.headers.get("Authorization", "")
        return ACCESS.get(auth.removeprefix("Bearer "))

    def log_message(self, *_):  # quiet
        pass

    def _session(self, uid: str, email: str) -> dict:
        a, r = secrets.token_hex(16), secrets.token_hex(16)
        ACCESS[a] = uid
        REFRESH[r] = uid
        return {"access_token": a, "refresh_token": r, "expires_in": 3600, "user": {"id": uid, "email": email}}

    def do_POST(self) -> None:  # noqa: N802
        if self.headers.get("apikey") != KEY:
            return self._send(401, {"message": "no api key"})
        u = urlparse(self.path)
        q = parse_qs(u.query)
        b = self._body()
        try:
            if u.path == "/auth/v1/signup":
                email, pw = b["email"].lower(), b["password"]
                if email in USERS:
                    return self._send(422, {"msg": "User already registered"})
                uid = str(uuid.uuid4())
                with psycopg.connect(self.dsn, autocommit=True) as c:
                    c.execute("insert into auth.users (id, email) values (%s, %s)", (uid, email))
                USERS[email] = (uid, hashlib.sha256(pw.encode()).hexdigest())
                return self._send(200, self._session(uid, email))
            if u.path == "/auth/v1/token" and q.get("grant_type") == ["password"]:
                email = b["email"].lower()
                rec = USERS.get(email)
                if not rec or rec[1] != hashlib.sha256(b["password"].encode()).hexdigest():
                    return self._send(400, {"error_description": "Invalid login credentials"})
                return self._send(200, self._session(rec[0], email))
            if u.path == "/auth/v1/token" and q.get("grant_type") == ["refresh_token"]:
                uid = REFRESH.pop(b.get("refresh_token", ""), None)
                if not uid:
                    return self._send(400, {"error_description": "Invalid Refresh Token"})
                email = next((e for e, (i, _) in USERS.items() if i == uid), "")
                return self._send(200, self._session(uid, email))
            user = self._user()
            if u.path == "/rest/v1/projects":
                if not user:
                    return self._send(401, {"message": "JWT expired"})
                rows = run(self.dsn, user, "insert into public.projects (name) values (%s) returning id, name, latest_version", (b["name"],))
                return self._send(201, [{"id": str(r[0]), "name": r[1], "latest_version": r[2]} for r in rows])
            if u.path == "/rest/v1/shares":
                if not user:
                    return self._send(401, {"message": "JWT expired"})
                rows = run(self.dsn, user, "insert into public.shares (project_id) values (%s) returning token", (b["project_id"],))
                return self._send(201, [{"token": r[0]} for r in rows])
            m = re.fullmatch(r"/rest/v1/rpc/(\w+)", u.path)
            if m and m.group(1) == "save_version":
                rows = run(self.dsn, user, "select public.save_version(%s, %s::jsonb, %s)", (b["p_project"], json.dumps(b["p_document"]), b.get("p_note", "")))
                return self._send(200, rows[0][0])
            if m and m.group(1) == "shared_design":
                rows = run(self.dsn, user, "select public.shared_design(%s)", (b["p_token"],))
                return self._send(200, rows[0][0])
            if m and m.group(1) == "revoke_share":
                rows = run(self.dsn, user, "select public.revoke_share(%s)", (b["p_token"],))
                return self._send(200, rows[0][0])
            return self._send(404, {"message": "not served by the mock"})
        except psycopg.Error as e:
            return self._send(400, {"message": str(e).splitlines()[0]})

    def do_GET(self) -> None:  # noqa: N802
        if self.headers.get("apikey") != KEY:
            return self._send(401, {"message": "no api key"})
        user = self._user()
        if not user:
            return self._send(401, {"message": "JWT expired"})
        u = urlparse(self.path)
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        try:
            if u.path == "/rest/v1/projects":
                rows = run(self.dsn, user, "select id, name, latest_version from public.projects order by updated_at desc")
                return self._send(200, [{"id": str(r[0]), "name": r[1], "latest_version": r[2]} for r in rows])
            if u.path == "/rest/v1/project_versions":
                pid = q["project_id"].removeprefix("eq.")
                if "version" in q:
                    rows = run(self.dsn, user, "select document from public.project_versions where project_id = %s and version = %s", (pid, int(q["version"].removeprefix("eq."))))
                    return self._send(200, [{"document": r[0]} for r in rows])
                rows = run(self.dsn, user, "select version, note, created_at from public.project_versions where project_id = %s order by version desc", (pid,))
                return self._send(200, [{"version": r[0], "note": r[1], "created_at": r[2].isoformat()} for r in rows])
            if u.path == "/rest/v1/shares":
                pid = q["project_id"].removeprefix("eq.")
                rows = run(self.dsn, user, "select token, label, version, revoked_at from public.shares where project_id = %s order by created_at desc", (pid,))
                return self._send(200, [{"token": r[0], "label": r[1], "version": r[2], "revoked_at": r[3]} for r in rows])
            return self._send(404, {"message": "not served by the mock"})
        except psycopg.Error as e:
            return self._send(400, {"message": str(e).splitlines()[0]})


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--dsn", required=True)
    ap.add_argument("--port", type=int, default=54321)
    a = ap.parse_args()
    Handler.dsn = a.dsn
    ThreadingHTTPServer(("127.0.0.1", a.port), Handler).serve_forever()


if __name__ == "__main__":
    main()
