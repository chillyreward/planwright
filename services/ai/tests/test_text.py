from __future__ import annotations

import planwright
import pytest

from planwright_ai import text_layout as t


def apply(r):
    s = planwright.Session()
    s.batch(r["steps"])
    return s


def test_sizes_shapes_and_places_are_understood():
    b = t.parse("L-shaped kitchen 3.6 by 2.8 m, sink under the window on the long wall, fridge at the end")
    assert (b.width, b.depth, b.shape, b.window, b.sink_under_window, b.tall_at_end) == (3600, 2800, "l", "long", True, True)
    assert t.parse("galley 2400mm x 4200mm").shape == "galley"
    assert t.parse("U shaped kitchen 3000 × 3000").shape == "u"


@pytest.mark.parametrize(
    "text, runs",
    [
        ("straight kitchen 3600 x 2400, sink", 1),
        ("L-shaped kitchen 3600 x 2800, window on the long wall with the sink under it, hob on the short wall, fridge at the end", 2),
        ("U-shaped kitchen 3000 x 3000, no wall units", 3),
        ("galley kitchen 2400 x 4200, hob", 2),
    ],
)
def test_kitchens_come_out_as_steps_the_engine_accepts(text, runs):
    r = t.lay_out(text, None)
    s = apply(r)
    d = s.document()
    walls_with_base = {i["mount"]["wallId"] for i in d["items"].values() if i.get("type") == "cabinet" and i["mount"].get("elevation", 0) == 0}
    assert len(walls_with_base) == runs, (text, walls_with_base)
    assert any(i.get("type") == "worktop" for i in d["items"].values())
    if "no wall units" in text:
        assert not any(i.get("kind") == "wall" for i in d["items"].values())
    # One undo step for the whole room.
    s.undo()
    assert s.document()["walls"] == {}


def test_the_sink_goes_under_the_window():
    r = t.lay_out("L-shaped kitchen 3600 x 2800, window on the long wall with the sink under it, hob on the short wall", None)
    cut = [s for s in r["steps"] if s["cmd"] == "worktop.addCutout"]
    assert {c["params"]["kind"] for c in cut} == {"sink", "hob"}
    s = apply(r)
    d = s.document()
    win = next(o for o in d["openings"].values() if o["kind"] == "window")
    sink_top = next(i for i in d["items"].values() if i.get("type") == "worktop" and any(c["kind"] == "sink" for c in i.get("cutouts", [])))
    c = next(c for c in sink_top["cutouts"] if c["kind"] == "sink")
    centre = sink_top["mount"]["offset"] + c["x"] + c["width"] / 2
    assert sink_top["mount"]["wallId"] == win["wallId"]
    assert abs(centre - win["offset"]) <= 10


def test_no_size_is_a_question_not_a_guess():
    with pytest.raises(ValueError, match="size"):
        t.lay_out("a nice kitchen", None)


def test_a_room_goes_beside_an_existing_design():
    first = apply(t.lay_out("bedroom 4000 x 3500", None)).document()
    r = t.lay_out("study 3000 x 3000", first)
    xs = [p[0] for p in r["steps"][0]["params"]["points"]]
    assert min(xs) >= 4000 + 2000
