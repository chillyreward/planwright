"""The Python bindings behave like the engine everywhere else."""

import planwright
import pytest


def test_commands_run_refuse_preview_batch_and_undo():
    s = planwright.Session()
    r = s.run("wall.addChain", {"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": True})
    assert r["walls"] == ["w1", "w2", "w3", "w4"]
    with pytest.raises(planwright.Refused):
        s.run("opening.add", {"wall": "w1", "kind": "door", "offset": 100, "width": 900})
    assert s.document()["openings"] == {}
    pv = s.preview([{"cmd": "opening.add", "params": {"wall": "w1", "kind": "window", "offset": 2000, "width": 1200}}])
    assert pv["ok"] and len(pv["summary"]["openings"]["added"]) == 1
    assert s.document()["openings"] == {}
    s.batch([
        {"cmd": "opening.add", "params": {"wall": "w1", "kind": "window", "offset": 2000, "width": 1200}},
        {"cmd": "opening.add", "params": {"wall": "w3", "kind": "door", "offset": 600, "width": 900}},
    ])
    assert len(s.document()["openings"]) == 2
    s.undo()
    assert s.document()["openings"] == {}


def test_files_are_python_s_business():
    s = planwright.Session()
    with pytest.raises(planwright.Refused, match="cannot read or write files"):
        s.run("file.save", {"path": "x.planwright"})


def test_a_design_round_trips_and_the_command_list_is_complete():
    s = planwright.Session()
    s.run("wall.add", {"from": [0, 0], "to": [3000, 0]})
    again = planwright.Session(s.document())
    assert again.document()["walls"] == s.document()["walls"]
    ids = {c["id"] for c in planwright.commands()}
    assert {"batch.run", "batch.preview", "electrical.suggest", "render.photo"} <= ids
    assert planwright.SCHEMA_VERSION >= 5
