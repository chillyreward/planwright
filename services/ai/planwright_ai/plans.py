"""Walls (as axis lines in millimetres) and doorways to engine steps."""

from __future__ import annotations

from typing import Any

from .engine import Planner, bbox
from .geometry import Line

WALL_THICKNESS = (50, 600)
DOOR_WIDTH = (600, 1500)


def plan_steps(
    planner: Planner,
    lines: list[Line],
    doors: list[tuple[float, float, Line]],
    default_thickness: int,
    height: int | None,
) -> None:
    """Adds a ``wall.add`` per line and an ``opening.add`` per doorway. A design that already has
    walls gets the new plan beside it (2 m to the right), never on top of it."""
    if not lines:
        return
    dx = dy = 0.0
    box = bbox(planner.base)
    min_x = min(min(l.ends()[0][0], l.ends()[1][0]) for l in lines)
    min_y = min(min(l.ends()[0][1], l.ends()[1][1]) for l in lines)
    if box is not None:
        dx = box[2] + 2000 - min_x
        dy = box[1] - min_y
        planner.notes.append("The design already has walls: the plan is placed 2 m to their right.")
    else:
        dx, dy = -min_x, -min_y
    # Longest first, so short strokes join walls that already exist.
    for l in sorted(lines, key=lambda l: -l.length):
        (ax, ay), (bx, by) = l.ends()
        p: dict[str, Any] = {
            "from": [round(ax + dx), round(ay + dy)],
            "to": [round(bx + dx), round(by + dy)],
        }
        t = default_thickness
        if l.thickness is not None:
            t = int(round(l.thickness / 10.0) * 10)
            t = min(max(t, WALL_THICKNESS[0]), WALL_THICKNESS[1])
        p["thickness"] = t
        if height:
            p["height"] = height
        planner.step("wall.add", p, required=False)
    for centre, width, l in doors:
        w = int(round(width / 10.0) * 10)
        if not DOOR_WIDTH[0] <= w <= DOOR_WIDTH[1]:
            continue
        at = (centre, l.offset) if l.horizontal else (l.offset, centre)
        planner.step(
            "opening.add",
            {"kind": "door", "at": [round(at[0] + dx), round(at[1] + dy)], "width": w},
            required=False,
        )
