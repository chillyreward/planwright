"""Optional language and vision models, for what rules cannot do well: hand-written numbers on a
sketch, wobbly pen lines, and descriptions in ordinary sentences.

Set up with environment variables (never in code or files):

- ``PLANWRIGHT_AI_PROVIDER``: ``none`` (default), ``anthropic`` or ``openai`` (any service with an
  OpenAI-style chat API, including a model on your own machine through Ollama or LM Studio);
- ``PLANWRIGHT_AI_MODEL``: the model's name;
- ``ANTHROPIC_API_KEY`` or ``PLANWRIGHT_AI_KEY``: the key, where the service needs one;
- ``PLANWRIGHT_AI_BASE_URL``: for ``openai``, e.g. ``http://127.0.0.1:11434/v1`` (Ollama).

A model never changes the design: it answers with walls or steps, which go through the engine's
checks like everything else. If its answer cannot be used, the rules' answer is returned with a
note saying so.
"""

from __future__ import annotations

import base64
import json
import os
import re
from dataclasses import dataclass
from typing import Any

import httpx

TIMEOUT = 120.0


class ProviderError(Exception):
    pass


@dataclass
class Provider:
    kind: str
    model: str
    key: str | None
    base_url: str
    client: httpx.Client

    @property
    def label(self) -> str:
        return f"model: {self.model}"

    def complete(self, system: str, text: str, image: tuple[bytes, str] | None = None) -> str:
        try:
            if self.kind == "anthropic":
                return self._anthropic(system, text, image)
            return self._openai(system, text, image)
        except httpx.HTTPError as e:
            raise ProviderError(f"the model service did not answer: {e}") from e

    def _anthropic(self, system: str, text: str, image: tuple[bytes, str] | None) -> str:
        content: list[dict[str, Any]] = []
        if image is not None:
            content.append(
                {
                    "type": "image",
                    "source": {"type": "base64", "media_type": image[1], "data": base64.b64encode(image[0]).decode()},
                }
            )
        content.append({"type": "text", "text": text})
        r = self.client.post(
            f"{self.base_url}/v1/messages",
            headers={"x-api-key": self.key or "", "anthropic-version": "2023-06-01", "content-type": "application/json"},
            json={"model": self.model, "max_tokens": 8000, "system": system, "messages": [{"role": "user", "content": content}]},
            timeout=TIMEOUT,
        )
        if r.status_code >= 400:
            raise ProviderError(f"the model service said {r.status_code}: {r.text[:300]}")
        data = r.json()
        return "".join(part.get("text", "") for part in data.get("content", []) if part.get("type") == "text")

    def _openai(self, system: str, text: str, image: tuple[bytes, str] | None) -> str:
        user: list[dict[str, Any]] = [{"type": "text", "text": text}]
        if image is not None:
            url = f"data:{image[1]};base64,{base64.b64encode(image[0]).decode()}"
            user.append({"type": "image_url", "image_url": {"url": url}})
        headers = {"content-type": "application/json"}
        if self.key:
            headers["authorization"] = f"Bearer {self.key}"
        r = self.client.post(
            f"{self.base_url}/chat/completions",
            headers=headers,
            json={"model": self.model, "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}]},
            timeout=TIMEOUT,
        )
        if r.status_code >= 400:
            raise ProviderError(f"the model service said {r.status_code}: {r.text[:300]}")
        choices = r.json().get("choices") or []
        if not choices:
            raise ProviderError("the model service sent no answer")
        return choices[0].get("message", {}).get("content") or ""


def from_env(env: dict[str, str] | None = None, transport: httpx.BaseTransport | None = None) -> Provider | None:
    env = dict(os.environ) if env is None else env
    kind = env.get("PLANWRIGHT_AI_PROVIDER", "none").strip().lower()
    if kind in ("", "none"):
        return None
    model = env.get("PLANWRIGHT_AI_MODEL", "").strip()
    client = httpx.Client(transport=transport) if transport else httpx.Client()
    if kind == "anthropic":
        key = env.get("ANTHROPIC_API_KEY") or env.get("PLANWRIGHT_AI_KEY")
        if not key:
            raise ProviderError("PLANWRIGHT_AI_PROVIDER is anthropic but ANTHROPIC_API_KEY is not set")
        return Provider("anthropic", model or "claude-sonnet-5-5", key, env.get("PLANWRIGHT_AI_BASE_URL", "https://api.anthropic.com").rstrip("/"), client)
    if kind == "openai":
        base = env.get("PLANWRIGHT_AI_BASE_URL", "").rstrip("/")
        if not base or not model:
            raise ProviderError("for an OpenAI-style service set PLANWRIGHT_AI_BASE_URL and PLANWRIGHT_AI_MODEL")
        return Provider("openai", model, env.get("PLANWRIGHT_AI_KEY"), base, client)
    raise ProviderError(f"PLANWRIGHT_AI_PROVIDER is none, anthropic or openai, not {kind}")


def json_in(text: str) -> dict[str, Any]:
    """The first JSON object in a model's answer (models sometimes wrap it in prose or fences)."""
    fenced = re.search(r"```(?:json)?\s*(\{.*?\})\s*```", text, re.S)
    candidates = [fenced.group(1)] if fenced else []
    start = text.find("{")
    end = text.rfind("}")
    if start != -1 and end > start:
        candidates.append(text[start : end + 1])
    for c in candidates:
        try:
            v = json.loads(c)
            if isinstance(v, dict):
                return v
        except json.JSONDecodeError:
            continue
    raise ProviderError("the model's answer had no JSON in it")


SKETCH_SYSTEM = """You read floor plan drawings (hand sketches, photos, scans) for an interior design tool.
Answer with JSON only, in this shape:
{"walls": [{"from": [x, y], "to": [x, y], "thickness": mm}],
 "doors": [{"at": [x, y], "width": mm}],
 "windows": [{"at": [x, y], "width": mm}],
 "notes": ["anything uncertain"]}
Rules: millimetres; x to the right, y DOWN the page; the top-left corner of the plan is near [0, 0].
Use the dimensions written on the drawing where there are any; say in notes which ones you used.
Every wall is a straight centreline from corner to corner; walls that meet share exactly the same
corner point. Doors and windows: "at" is the middle of the opening, on a wall's centreline.
Do not invent rooms or openings that are not drawn."""

LAYOUT_SYSTEM = """You turn a designer's description of a room into commands for an interior design tool.
Answer with JSON only: {"steps": [{"cmd": "...", "params": {...}}], "notes": ["..."]}.
Lengths are whole millimetres; plan x runs right and y DOWN. Use only these commands:
- wall.addChain {points: [[x,y],...], closed: true, thickness}  (draw rooms clockwise: top, right, bottom, left; walls get ids in order, see `ids`)
- opening.add {kind: door|window, wall: id, offset: mm from the wall's first point to the opening's middle, width, height, sillHeight}
- item.add {kind: base|wall|tall|corner|filler|worktop|sofa|bed|table|chair|desk|wardrobe|block, wall: id, side: positive, offset, width} or furniture {kind, at: [x, y], rotation}
- run.fill {wall: id, side: positive, row: base|wall|tall}
- worktop.fit {wall: id, side: positive}
- worktop.addCutout {item: id, kind: sink|hob, width, depth}
- room.name {at: [x, y], name}
With a closed clockwise chain the positive side of every wall faces into the room.
The ids that new walls and items will get are given to you; never use other ids.
Only lay out what the description asks for; list anything you could not do in notes."""


def plan_from_model(provider: Provider, image: bytes, mime: str, known_length_mm: float | None) -> dict[str, Any]:
    hint = ""
    if known_length_mm:
        hint = f" The longest wall is {known_length_mm:.0f} mm long."
    answer = provider.complete(SKETCH_SYSTEM, "Read the walls, doors and windows of this floor plan." + hint, (image, mime))
    data = json_in(answer)
    if not isinstance(data.get("walls"), list) or not data["walls"]:
        raise ProviderError("the model found no walls")
    return data
