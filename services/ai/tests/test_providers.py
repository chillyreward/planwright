"""Models through their HTTP APIs, with canned answers in each service's format (no network, no
key). They check the requests carry what the services expect, and that whatever comes back still
goes through the engine."""

from __future__ import annotations

import json

import httpx
import planwright
import pytest

from planwright_ai import providers
from planwright_ai.app import model_layout, model_plan
from planwright_ai.engine import Planner

SKETCH_ANSWER = {
    "walls": [
        {"from": [0, 0], "to": [6000, 0]},
        {"from": [6000, 0], "to": [6000, 4000]},
        {"from": [6000, 4000], "to": [0, 4000]},
        {"from": [0, 4000], "to": [0, 0]},
        {"from": [3500, 0], "to": [3500, 4000], "thickness": 100},
    ],
    "doors": [{"at": [3500, 1450], "width": 900}],
    "windows": [{"at": [1500, 0], "width": 1200}],
    "notes": ["Used the written 6000 and 4000."],
}


def anthropic_transport(answer_text: str, seen: list):
    def handle(request: httpx.Request) -> httpx.Response:
        seen.append(request)
        return httpx.Response(200, json={"content": [{"type": "text", "text": answer_text}], "stop_reason": "end_turn"})

    return httpx.MockTransport(handle)


def openai_transport(answer_text: str, seen: list):
    def handle(request: httpx.Request) -> httpx.Response:
        seen.append(request)
        return httpx.Response(200, json={"choices": [{"message": {"role": "assistant", "content": answer_text}}]})

    return httpx.MockTransport(handle)


def test_no_provider_unless_one_is_set_and_a_missing_key_is_named():
    assert providers.from_env({}) is None
    with pytest.raises(providers.ProviderError, match="ANTHROPIC_API_KEY"):
        providers.from_env({"PLANWRIGHT_AI_PROVIDER": "anthropic"})


def test_anthropic_reads_a_sketch_and_the_engine_checks_it():
    seen: list = []
    p = providers.from_env(
        {"PLANWRIGHT_AI_PROVIDER": "anthropic", "ANTHROPIC_API_KEY": "test-key-not-real"},
        anthropic_transport("Here it is:\n```json\n" + json.dumps(SKETCH_ANSWER) + "\n```", seen),
    )
    data = providers.plan_from_model(p, b"\x89PNG\r\n\x1a\nfake", "image/png", 6000)
    body = json.loads(seen[0].content)
    assert seen[0].headers["x-api-key"] == "test-key-not-real"
    assert body["messages"][0]["content"][0]["type"] == "image"
    assert "6000 mm" in body["messages"][0]["content"][1]["text"]
    planner = Planner(None)
    model_plan(planner, data, 100, None)
    out = planner.result("Plan", p.label)
    s = planwright.Session()
    s.batch(out["steps"])
    d = s.document()
    assert len(d["openings"]) == 2
    assert {o["kind"] for o in d["openings"].values()} == {"door", "window"}


def test_an_openai_style_local_model_lays_out_a_room_and_bad_steps_are_dropped():
    answer = {
        "steps": [
            {"cmd": "wall.addChain", "params": {"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": True}},
            {"cmd": "opening.add", "params": {"kind": "window", "wall": "w1", "offset": 2000, "width": 1200}},
            {"cmd": "file.save", "params": {"path": "/etc/passwd"}},
            {"cmd": "opening.add", "params": {"kind": "door", "wall": "w9", "offset": 500, "width": 900}},
        ],
        "notes": [],
    }
    seen: list = []
    p = providers.from_env(
        {"PLANWRIGHT_AI_PROVIDER": "openai", "PLANWRIGHT_AI_BASE_URL": "http://127.0.0.1:11434/v1", "PLANWRIGHT_AI_MODEL": "local-model"},
        openai_transport(json.dumps(answer), seen),
    )
    out = model_layout(p, "a 4 by 3 m study with a window", None)
    cmds = [s["cmd"] for s in out["steps"]]
    assert cmds == ["wall.addChain", "opening.add"]
    assert any("file.save" in n for n in out["notes"]) and any("w9" in n for n in out["notes"])
    assert "authorization" not in seen[0].headers
    assert "next new wall is w1" in json.loads(seen[0].content)["messages"][1]["content"][0]["text"]


def test_an_answer_without_json_is_an_error_not_a_guess():
    with pytest.raises(providers.ProviderError):
        providers.json_in("I could not read the drawing, sorry.")
