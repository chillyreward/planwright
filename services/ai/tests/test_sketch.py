"""The stage 7 checkpoint, as far as rules go: a photographed hand sketch becomes walls the
designer only has to correct."""

from __future__ import annotations

import math

import pytest

from conftest import TRUE_DOORS, TRUE_WALLS, draw_sketch

from planwright_ai.engine import Planner
from planwright_ai.plans import plan_steps
from planwright_ai.sketch import read_sketch


def _walls_mm(r):
    # Coordinates start wherever the plan sat on the page: compare from its top-left corner.
    ends = [l.ends() for l in r.lines]
    x0 = min(min(a[0], b[0]) for a, b in ends)
    y0 = min(min(a[1], b[1]) for a, b in ends)
    return [((a[0] - x0, a[1] - y0), (b[0] - x0, b[1] - y0)) for a, b in ends]


def _matches(found, true, tol):
    """Each true wall has a found wall whose ends are within ``tol`` mm (either way round)."""
    missing = []
    for a, b in true:
        ok = any(
            (math.dist(a, f[0]) <= tol and math.dist(b, f[1]) <= tol)
            or (math.dist(a, f[1]) <= tol and math.dist(b, f[0]) <= tol)
            for f in found
        )
        if not ok:
            missing.append((a, b))
    return missing


@pytest.mark.parametrize("seed", range(1, 11))
def test_a_photographed_hand_sketch_gives_the_walls_within_a_correctable_margin(seed):
    # Ten different hands, pens and photos of the same plan.
    r = read_sketch(draw_sketch(seed=seed), known_longest_mm=6000)
    found = _walls_mm(r)
    # A sketch is not to scale: every wall within 4 % of the plan's size of where it was drawn.
    missing = _matches(found, TRUE_WALLS, tol=250)
    assert not missing, f"missing {missing}; found {found}; notes {r.notes}"
    # Nothing invented: no more walls than drawn (each wall may be split where walls cross).
    assert len(found) <= len(TRUE_WALLS) + 1, found
    # Both doorways.
    ends = [l.ends() for l in r.lines]
    x0 = min(min(a[0], b[0]) for a, b in ends)
    y0 = min(min(a[1], b[1]) for a, b in ends)
    for at, width in TRUE_DOORS:
        def near(c, l):
            p = (c - x0, l.offset - y0) if l.horizontal else (l.offset - x0, c - y0)
            return math.dist(at, p) <= 300

        assert any(abs(w - width) <= 200 and near(c, l) for c, w, l in r.doors), r.doors


def test_the_reading_becomes_steps_the_engine_accepts_as_one_change():
    r = read_sketch(draw_sketch(seed=11), known_longest_mm=6000)
    p = Planner(None)
    plan_steps(p, r.lines, r.doors, 100, None)
    out = p.result("Plan", "line finder")
    kinds = [s["cmd"] for s in out["steps"]]
    assert kinds.count("wall.add") >= 5 and kinds.count("opening.add") == 2, kinds
    # Two rooms close.
    import planwright

    s = planwright.Session()
    s.batch(out["steps"])
    rooms = s.run("room.detect")
    assert len(rooms["rooms"] if isinstance(rooms, dict) else rooms) == 2, rooms
    # And one undo takes it all back.
    s.undo()
    assert s.document()["walls"] == {}


def test_without_a_known_length_the_scale_is_stated_not_hidden(hand_sketch):
    r = read_sketch(hand_sketch, known_longest_mm=None)
    assert any("4 000 mm" in n for n in r.notes)
    longest = max(l.length for l in r.lines)
    assert abs(longest - 4000) <= 50
