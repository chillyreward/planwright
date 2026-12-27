"""The HTTP service the app talks to (``planwright-ai``; 127.0.0.1:8765 unless HOST / PORT say
otherwise). Every answer is ``{title, source, steps, notes, summary}``: engine commands, already
checked against the designer's design, that the app shows as a suggestion.

Endpoints:

- ``GET  /v1/health``
- ``POST /v1/plan/import``      a photo, scan or CAD PDF of a plan (base64) → walls and doors
- ``POST /v1/layout/from-text`` a description → a room, its openings and a kitchen
- ``POST /v1/electrical/suggest`` the design and rules → sockets, lights, switches
"""

from __future__ import annotations

import base64
import binascii
import os
import re
from typing import Any

import planwright
from fastapi import Depends, FastAPI, Header, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from pydantic import BaseModel, Field

from . import __version__, providers, text_layout
from .engine import Planner, bbox
from .pdfplan import read_pdf
from .plans import plan_steps
from .sketch import read_sketch

MAX_UPLOAD = 20 * 1024 * 1024


class PlanImport(BaseModel):
    filename: str = ""
    data: str = Field(description="the file, base64")
    knownLengthMm: float | None = Field(default=None, ge=500, le=100_000)
    scale: float = Field(default=50, ge=1, le=1000, description="drawing scale of a PDF, 1:scale")
    thickness: int = Field(default=100, ge=50, le=600)
    height: int | None = Field(default=None, ge=1000, le=6000)
    design: dict[str, Any] | None = None


class LayoutRequest(BaseModel):
    text: str = Field(max_length=2000)
    design: dict[str, Any] | None = None
    thickness: int = Field(default=100, ge=50, le=600)


class ElectricalRequest(BaseModel):
    design: dict[str, Any]
    rules: dict[str, Any] | None = None


def create_app(provider: providers.Provider | None = None, use_env: bool = True) -> FastAPI:
    app = FastAPI(title="Planwright assistant", version=__version__)
    if provider is None and use_env:
        provider = providers.from_env()
    origins = [o.strip() for o in os.environ.get("PLANWRIGHT_AI_ORIGINS", "http://127.0.0.1:8080,http://localhost:8080").split(",") if o.strip()]
    app.add_middleware(CORSMiddleware, allow_origins=origins, allow_methods=["GET", "POST"], allow_headers=["*"])
    token = os.environ.get("PLANWRIGHT_AI_TOKEN")

    def auth(authorization: str | None = Header(default=None)) -> None:
        if token and authorization != f"Bearer {token}":
            raise HTTPException(401, "this service needs its token")

    def refuse(e: Exception) -> HTTPException:
        return HTTPException(422, str(e))

    @app.get("/v1/health")
    def health() -> dict[str, Any]:
        if provider is None:
            summary = "Reading plans and descriptions with rules only (no model set up)."
        else:
            summary = f"Using {provider.model} for sketches and descriptions, rules as the fallback."
        return {"ok": True, "version": __version__, "provider": provider.kind if provider else "none", "summary": summary, "engineSchema": planwright.SCHEMA_VERSION}

    @app.post("/v1/plan/import", dependencies=[Depends(auth)])
    def plan_import(req: PlanImport) -> dict[str, Any]:
        try:
            raw = base64.b64decode(req.data, validate=True)
        except (binascii.Error, ValueError) as e:
            raise refuse(ValueError(f"the file did not arrive whole: {e}")) from e
        if len(raw) > MAX_UPLOAD:
            raise refuse(ValueError("files up to 20 MB, please"))
        name = req.filename or "plan"
        planner = Planner(req.design)
        try:
            if raw[:5] == b"%PDF-":
                r = read_pdf(raw, req.knownLengthMm, req.scale)
                planner.notes.extend(r.notes)
                plan_steps(planner, r.lines, r.doors, req.thickness, req.height)
                source = "PDF lines"
            else:
                source = ""
                if provider is not None:
                    mime = "image/png" if raw[:8] == b"\x89PNG\r\n\x1a\n" else "image/jpeg"
                    try:
                        data = providers.plan_from_model(provider, raw, mime, req.knownLengthMm)
                        model_plan(planner, data, req.thickness, req.height)
                        source = provider.label
                    except (providers.ProviderError, planwright.Refused) as e:
                        planner = Planner(req.design)
                        planner.notes.append(f"The model's reading could not be used ({e}); this is the line finder's.")
                if not source:
                    r = read_sketch(raw, req.knownLengthMm)
                    planner.notes.extend(r.notes)
                    plan_steps(planner, r.lines, r.doors, req.thickness, req.height)
                    source = "line finder"
            if not planner.steps:
                raise ValueError("no walls could be read from this file")
            return planner.result(f"Plan from {name}", source)
        except (ValueError, planwright.Refused) as e:
            raise refuse(e) from e

    @app.post("/v1/layout/from-text", dependencies=[Depends(auth)])
    def layout(req: LayoutRequest) -> dict[str, Any]:
        if provider is not None:
            try:
                return model_layout(provider, req.text, req.design)
            except (providers.ProviderError, planwright.Refused, ValueError) as e:
                try:
                    out = text_layout.lay_out(req.text, req.design, req.thickness)
                except (ValueError, planwright.Refused) as e2:
                    raise refuse(e2) from e2
                out["notes"].insert(0, f"The model's layout could not be used ({e}); this is the rules' layout.")
                return out
        try:
            return text_layout.lay_out(req.text, req.design, req.thickness)
        except (ValueError, planwright.Refused) as e:
            raise refuse(e) from e

    @app.post("/v1/electrical/suggest", dependencies=[Depends(auth)])
    def electrical(req: ElectricalRequest) -> dict[str, Any]:
        try:
            s = planwright.Session(req.design)
            r = s.run("electrical.suggest", {"rules": req.rules} if req.rules is not None else {})
        except planwright.Refused as e:
            raise refuse(e) from e
        return {"title": "Electrical points", "source": "electrical rules", "steps": r["steps"], "notes": r["notes"], "summary": r["summary"]}

    return app


def model_plan(planner: Planner, data: dict[str, Any], thickness: int, height: int | None) -> None:
    """A model's reading (walls, doors, windows in mm) to steps; walls it got wrong are refused
    by the engine and noted, not guessed at."""
    def pt(v: Any) -> list[int]:
        if not (isinstance(v, list) and len(v) == 2 and all(isinstance(c, (int, float)) for c in v)):
            raise providers.ProviderError("a wall or opening without a proper [x, y] point")
        return [int(round(v[0])), int(round(v[1]))]

    walls = data.get("walls") or []
    xs = [c for w in walls for c in (pt(w.get("from"))[0], pt(w.get("to"))[0])]
    ys = [c for w in walls for c in (pt(w.get("from"))[1], pt(w.get("to"))[1])]
    box = bbox(planner.base)
    dx, dy = (-min(xs), -min(ys)) if box is None else (box[2] + 2000 - min(xs), box[1] - min(ys))
    if box is not None:
        planner.notes.append("The design already has walls: the plan is placed 2 m to their right.")
    move = lambda p: [p[0] + dx, p[1] + dy]  # noqa: E731
    for w in walls:
        p: dict[str, Any] = {"from": move(pt(w.get("from"))), "to": move(pt(w.get("to")))}
        t = w.get("thickness")
        p["thickness"] = int(min(max(t, 50), 600)) if isinstance(t, (int, float)) else thickness
        if height:
            p["height"] = height
        planner.step("wall.add", p, required=False)
    for kind in ("door", "window"):
        for o in data.get(kind + "s") or []:
            width = o.get("width")
            if not isinstance(width, (int, float)):
                continue
            planner.step("opening.add", {"kind": kind, "at": move(pt(o.get("at"))), "width": int(round(width))}, required=False)
    planner.notes.extend(str(n) for n in data.get("notes") or [] if isinstance(n, str))
    if not planner.steps:
        raise providers.ProviderError("none of the model's walls could be drawn")


ALLOWED = {"wall.addChain", "wall.add", "opening.add", "item.add", "run.fill", "worktop.fit", "worktop.addCutout", "room.name"}


def _next_ids(design: dict[str, Any] | None) -> dict[str, str]:
    out = {}
    for key, prefix in (("walls", "w"), ("items", "i"), ("openings", "o")):
        n = 0
        for k in (design or {}).get(key, {}) or {}:
            m = re.fullmatch(prefix + r"(\d+)", k)
            if m:
                n = max(n, int(m.group(1)))
        out[key] = f"{prefix}{n + 1}"
    return out


def model_layout(provider: providers.Provider, text: str, design: dict[str, Any] | None) -> dict[str, Any]:
    ids = _next_ids(design)
    box = bbox(design)
    where = "The design is empty: start at [0, 0]." if box is None else f"The design already has walls up to x = {box[2]:.0f}: start the new room at [{box[2] + 2000:.0f}, {box[1]:.0f}]."
    prompt = f"{text}\n\nids: the next new wall is {ids['walls']}, the next item {ids['items']} (numbers count up). {where}"
    answer = provider.complete(providers.LAYOUT_SYSTEM, prompt)
    data = providers.json_in(answer)
    steps = data.get("steps")
    if not isinstance(steps, list) or not steps:
        raise providers.ProviderError("the model sent no steps")
    planner = Planner(design)
    for s in steps:
        cmd = s.get("cmd") if isinstance(s, dict) else None
        if cmd not in ALLOWED:
            planner.notes.append(f"Left out a step the layout may not use: {cmd}.")
            continue
        planner.step(cmd, s.get("params") or {}, required=False)
    if not planner.steps:
        raise providers.ProviderError("none of the model's steps could be used")
    planner.notes.extend(str(n) for n in data.get("notes") or [] if isinstance(n, str))
    return planner.result("Layout", provider.label)


def main() -> None:
    import uvicorn

    host = os.environ.get("HOST", "127.0.0.1")
    port = int(os.environ.get("PORT", "8765"))
    uvicorn.run(create_app(), host=host, port=port)


if __name__ == "__main__":
    main()
