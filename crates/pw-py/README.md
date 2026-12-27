# pw-py: Planwright from Python

The engine's sessions and commands, for the AI service (`services/ai`) and scripts. Lengths are
whole millimetres; plan +x right, +y down. File commands are off: read and write files in Python.

```sh
pip install maturin
maturin develop --release          # in this folder, inside a virtual environment
```

```python
import planwright
s = planwright.Session()
s.run("wall.addChain", {"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": True})
s.preview([{"cmd": "opening.add", "params": {"wall": "w1", "kind": "window", "offset": 2000, "width": 1200}}])
s.batch([...])      # all or nothing, one undo step
s.undo()
planwright.commands()   # every command and its parameters
```

A refused command raises `planwright.Refused` and changes nothing. This crate is outside the Cargo
workspace (it links Python); CI builds and tests it in the `python` job.
