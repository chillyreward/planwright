"""The design engine (Planwright's own, through its Python bindings), used to check every step
before it leaves the service.

``Planner`` runs steps on a scratch copy of the designer's design, in order, so later steps can
use the ids earlier ones made (a door on the wall just drawn) and a step the engine refuses is
caught here, with its reason, instead of in the app.
"""

from __future__ import annotations

from typing import Any

import planwright


class Planner:
    def __init__(self, design: dict[str, Any] | None = None) -> None:
        self.base = design
        self.session = planwright.Session(design) if design else planwright.Session()
        self.steps: list[dict[str, Any]] = []
        self.notes: list[str] = []

    def step(self, cmd: str, params: dict[str, Any], required: bool = True) -> dict[str, Any] | None:
        """Runs a step; keeps it if the engine accepts it. An optional step that is refused is
        dropped with a note; a required one raises."""
        try:
            out = self.session.run(cmd, params)
        except planwright.Refused as e:
            if required:
                raise
            self.notes.append(f"Left out a {cmd}: {e}")
            return None
        self.steps.append({"cmd": cmd, "params": params})
        return out

    def document(self) -> dict[str, Any]:
        return self.session.document()

    def result(self, title: str, source: str) -> dict[str, Any]:
        """The suggestion, checked once more as one batch against the untouched design."""
        check = (planwright.Session(self.base) if self.base else planwright.Session()).preview(self.steps)
        if not check.get("ok"):
            refused = check.get("refused", {})
            raise planwright.Refused(f"step {refused.get('step')} would be refused: {refused.get('why')}")
        return {
            "title": title,
            "source": source,
            "steps": self.steps,
            "notes": self.notes,
            "summary": check.get("summary"),
        }


def bbox(design: dict[str, Any] | None) -> tuple[float, float, float, float] | None:
    """The design's drawn extent (min x, min y, max x, max y), or None when it has no walls."""
    if not design:
        return None
    vs = design.get("vertices") or {}
    if not vs:
        return None
    xs = [v["x"] for v in vs.values()]
    ys = [v["y"] for v in vs.values()]
    return min(xs), min(ys), max(xs), max(ys)
