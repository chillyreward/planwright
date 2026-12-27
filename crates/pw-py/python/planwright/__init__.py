"""Planwright's design engine from Python.

Lengths are whole millimetres; plan +x runs right and +y down. Commands are the same ones the app,
the CLI and the MCP server run; ``Session.commands()`` lists them with their parameters.
"""

from __future__ import annotations

import json
from typing import Any, Iterable

from ._planwright import SCHEMA_VERSION, Refused, commands_json
from ._planwright import Session as _Session

__all__ = ["Session", "Refused", "commands", "SCHEMA_VERSION"]


def commands() -> list[dict[str, Any]]:
    """Every command: id, label, params (a description) and changesDesign."""
    return json.loads(commands_json())


Step = dict[str, Any]


class Session:
    """One design with its undo history. Refused commands raise :class:`Refused` and change
    nothing. File commands are switched off: read and write files in Python."""

    def __init__(self, design: dict[str, Any] | str | None = None) -> None:
        text = json.dumps(design) if isinstance(design, dict) else design
        self._s = _Session(text)

    def run(self, command: str, params: dict[str, Any] | None = None) -> Any:
        return json.loads(self._s.run_json(command, json.dumps(params or {})))

    def batch(self, steps: Iterable[Step]) -> dict[str, Any]:
        """All the steps or none, as one undo step."""
        return self.run("batch.run", {"steps": list(steps)})

    def preview(self, steps: Iterable[Step], document: bool = False) -> dict[str, Any]:
        """What the steps would change, or which one would be refused; nothing changes."""
        return self.run("batch.preview", {"steps": list(steps), "document": document})

    def undo(self) -> Any:
        return self.run("undo")

    def document(self) -> dict[str, Any]:
        return json.loads(self._s.document_json())

    @property
    def revision(self) -> int:
        return self._s.revision()
