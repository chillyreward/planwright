from __future__ import annotations

import base64

from conftest import draw_pdf, draw_sketch
from fastapi.testclient import TestClient

from planwright_ai.app import create_app


def client():
    return TestClient(create_app(provider=None, use_env=False))


def test_health_says_rules_only_without_a_model():
    r = client().get("/v1/health")
    assert r.status_code == 200 and r.json()["provider"] == "none"


def test_a_sketch_and_a_pdf_come_back_as_checked_steps():
    c = client()
    for data, source in ((draw_sketch(), "line finder"), (draw_pdf(), "PDF lines")):
        r = c.post("/v1/plan/import", json={"filename": "plan", "data": base64.b64encode(data).decode(), "knownLengthMm": 6000})
        assert r.status_code == 200, r.text
        body = r.json()
        assert body["source"] == source
        assert len(body["summary"]["walls"]["added"]) >= 5


def test_bad_input_is_a_readable_refusal():
    c = client()
    r = c.post("/v1/plan/import", json={"data": base64.b64encode(b"not a picture").decode()})
    assert r.status_code == 422 and "picture" in r.json()["detail"]
    r = c.post("/v1/layout/from-text", json={"text": "make it nice"})
    assert r.status_code == 422 and "size" in r.json()["detail"]


def test_electrical_suggestions_through_the_service():
    c = client()
    room = c.post("/v1/layout/from-text", json={"text": "L-shaped kitchen 3600 x 2800, window on the long wall, hob on the short wall"}).json()
    import planwright

    s = planwright.Session()
    s.batch(room["steps"])
    r = c.post("/v1/electrical/suggest", json={"design": s.document()})
    assert r.status_code == 200, r.text
    kinds = [st["params"].get("kind") for st in r.json()["steps"] if st["cmd"] == "electrical.add"]
    assert "light" in kinds and "switch" in kinds and "doubleSocket" in kinds
