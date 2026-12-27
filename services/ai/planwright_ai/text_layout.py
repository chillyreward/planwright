"""A room from a short description, by rules (no model).

It understands the usual way designers describe a kitchen or a simple room:

- size: ``3600 x 2800``, ``3.6 by 2.8 m``, ``3600mm × 2800mm`` (first number left to right);
- shape: straight / single wall / one wall, galley / parallel, L-shaped, U-shaped;
- where things go: a window or door on the long, short, top, bottom, left or right wall; the sink
  under the window; the hob; a fridge or tall unit at the end; wall units (or none).

Anything it does not understand is listed in the notes rather than guessed. A model, when one is
set up, handles free sentences (see ``providers``); its answer goes through the same checks.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Any

from .engine import Planner, bbox

# Top, right, bottom, left: the closed chain drawn clockwise on the plan (y down), so every
# wall's positive side faces into the room.
SIDES = ("top", "right", "bottom", "left")


@dataclass
class Brief:
    width: int | None = None
    depth: int | None = None
    shape: str = "straight"
    window: str | None = None
    door: str | None = None
    sink_under_window: bool = False
    hob: str | None = None
    tall_at_end: bool = False
    wall_units: bool = True
    kitchen: bool = True
    unknown: list[str] = field(default_factory=list)


def _mm(value: str, unit: str | None) -> int:
    v = float(value)
    unit = (unit or "").lower()
    if unit.startswith("m") and not unit.startswith("mm"):
        return int(round(v * 1000))
    if unit.startswith("c"):
        return int(round(v * 10))
    if not unit and v < 30:
        # "3.6 by 2.8": metres.
        return int(round(v * 1000))
    return int(round(v))


SIZE = re.compile(
    r"(\d+(?:[.,]\d+)?)\s*(mm|cm|m|metres?|meters?)?\s*(?:x|×|by|\*)\s*(\d+(?:[.,]\d+)?)\s*(mm|cm|m|metres?|meters?)?",
    re.I,
)


def _wall_word(text: str, around: str) -> str | None:
    """Which wall a phrase like "window on the long wall" names."""
    m = re.search(around + r"[^.,;]*?\b(long|short|top|bottom|left|right|back|front|end)\b", text, re.I)
    if not m:
        return None
    return {"back": "top", "front": "bottom", "end": "right"}.get(m.group(1).lower(), m.group(1).lower())


def parse(text: str) -> Brief:
    t = " ".join(text.split())
    b = Brief()
    m = SIZE.search(t)
    if m:
        a = _mm(m.group(1).replace(",", "."), m.group(2) or m.group(4))
        c = _mm(m.group(3).replace(",", "."), m.group(4) or m.group(2))
        b.width, b.depth = a, c
    low = t.lower()
    if re.search(r"\bu[- ]?shape", low):
        b.shape = "u"
    elif re.search(r"\bl[- ]?shape|\bl[- ]kitchen|\bcorner kitchen", low):
        b.shape = "l"
    elif re.search(r"galley|parallel|two[- ]wall|double[- ]wall", low):
        b.shape = "galley"
    elif re.search(r"island", low):
        b.unknown.append("islands are not laid out yet; the run is straight")
    b.kitchen = bool(re.search(r"kitchen|sink|hob|cooker|cabinet|unit|worktop|fridge", low))
    b.window = _wall_word(t, r"window")
    b.door = _wall_word(t, r"door")
    b.sink_under_window = bool(re.search(r"sink[^.,;]*(under|below|beneath|in front of)[^.,;]*window", low))
    b.hob = _wall_word(t, r"(hob|cooker|stove)")
    b.tall_at_end = bool(re.search(r"(fridge|refrigerator|tall unit|larder|pantry)", low))
    if re.search(r"no wall units|without wall units|no upper", low):
        b.wall_units = False
    return b


def _side_of(word: str | None, width: int, depth: int) -> str | None:
    if word is None:
        return None
    if word == "long":
        return "top" if width >= depth else "left"
    if word == "short":
        return "right" if width >= depth else "top"
    return word if word in SIDES else None


def lay_out(text: str, design: dict[str, Any] | None, thickness: int = 100) -> dict[str, Any]:
    b = parse(text)
    p = Planner(design)
    p.notes.extend(f"Not understood: {u}." for u in b.unknown)
    if not b.width or not b.depth:
        raise ValueError("give the room's size, for example 3600 x 2800 (mm) or 3.6 by 2.8 m")
    if not (1500 <= b.width <= 20000 and 1500 <= b.depth <= 20000):
        raise ValueError("rooms from 1.5 m to 20 m each way, please")
    w, d = b.width, b.depth
    x0 = y0 = 0
    box = bbox(design)
    if box is not None:
        x0, y0 = int(box[2]) + 2000, int(box[1])
        p.notes.append("The design already has walls: the room is placed 2 m to their right.")
    chain = p.step(
        "wall.addChain",
        {"points": [[x0, y0], [x0 + w, y0], [x0 + w, y0 + d], [x0, y0 + d]], "closed": True, "thickness": thickness},
    )
    walls = dict(zip(SIDES, (chain or {}).get("walls", [])))
    length = {"top": w, "bottom": w, "left": d, "right": d}

    # Runs by shape: the main run is on the top wall (or the long one).
    if w >= d:
        runs = {"straight": ["top"], "l": ["top", "right"], "u": ["left", "top", "right"], "galley": ["top", "bottom"]}
    else:
        runs = {"straight": ["left"], "l": ["left", "top"], "u": ["top", "left", "bottom"], "galley": ["left", "right"]}
    runs = runs[b.shape]
    main = runs[0] if b.shape != "u" else runs[1]
    window = _side_of(b.window, w, d)
    if b.sink_under_window and window and window not in runs:
        runs = [window] + [r for r in runs if r != window][: len(runs) - 1]
        main = window
    door = _side_of(b.door, w, d)
    if door is None:
        free = [s for s in SIDES if s not in runs]
        door = free[0] if free else "bottom"
        p.notes.append(f"No door mentioned: put one on the {door} wall.")
    if window:
        p.step(
            "opening.add",
            {"kind": "window", "wall": walls[window], "offset": length[window] // 2, "width": 1200, "height": 1050, "sillHeight": 1050},
            required=False,
        )
    if door:
        # Near a corner, at the end away from the cabinet runs. A side's end `a` meets the side
        # before it in SIDES (clockwise), its end `b` the side after.
        i = SIDES.index(door)
        busy_a = SIDES[(i - 1) % 4] in runs
        busy_b = SIDES[(i + 1) % 4] in runs
        near = thickness // 2 + 150 + 450
        clear = thickness // 2 + 650 + 450  # past a 600 mm deep run
        if door in runs:
            off = length[door] - near
        elif not busy_a:
            off = near
        elif not busy_b:
            off = length[door] - near
        else:
            off = max(length[door] // 2, clear)
        p.step("opening.add", {"kind": "door", "wall": walls[door], "offset": off, "width": 900}, required=False)
    if not b.kitchen:
        return p.result(f"Room {w} × {d}", "rules")
    if b.tall_at_end:
        last = runs[-1]
        p.step(
            "item.add",
            {"kind": "tall", "wall": walls[last], "side": "positive", "offset": length[last] - thickness // 2 - 600, "width": 600},
            required=False,
        )
    for r in runs:
        p.step("run.fill", {"wall": walls[r], "side": "positive", "row": "base"}, required=False)
    for r in runs:
        p.step("worktop.fit", {"wall": walls[r], "side": "positive"}, required=False)
    if b.wall_units:
        for r in runs:
            p.step("run.fill", {"wall": walls[r], "side": "positive", "row": "wall"}, required=False)
    # Sink and hob as holes in the worktops.
    doc = p.document()
    tops = {
        wid: (iid, it)
        for iid, it in doc["items"].items()
        if it.get("type") == "worktop" and it["mount"].get("wallId") in walls.values()
        for wid in [it["mount"]["wallId"]]
    }
    def cut(side: str, kind: str, width: int, depth: int, centre: int | None) -> None:
        wid = walls.get(side)
        if wid not in tops:
            p.notes.append(f"No worktop on the {side} wall for the {kind}.")
            return
        iid, top = tops[wid]
        start = top["mount"]["offset"]
        x = (centre - start - width // 2) if centre is not None else (top["length"] - width) // 2
        x = max(60, min(x, top["length"] - width - 60))
        p.step(
            "worktop.addCutout",
            {"item": iid, "kind": kind, "x": x, "y": (top["depth"] - depth) // 2, "width": width, "depth": depth},
            required=False,
        )
    if b.sink_under_window and window in walls:
        cut(window, "sink", 760, 440, length[window] // 2)
    elif any(k in text.lower() for k in ("sink",)):
        cut(main, "sink", 760, 440, None)
    hob_side = _side_of(b.hob, w, d) or (runs[1] if len(runs) > 1 else None)
    if re.search(r"hob|cooker|stove", text, re.I):
        if hob_side and hob_side != main:
            cut(hob_side, "hob", 560, 490, None)
        elif hob_side == main or len(runs) == 1:
            p.notes.append("The hob shares the sink's run: place its cut-out yourself, away from the sink.")
    p.notes.append("Sink and hob holes use typical sizes (760 × 440, 560 × 490 mm); change them to the appliances' templates.")
    return p.result(f"{ {'straight': 'Straight', 'l': 'L-shaped', 'u': 'U-shaped', 'galley': 'Galley'}[b.shape] } kitchen {w} × {d}", "rules")
