# Planwright assistant service

Reads floor plans from photos, scans and CAD PDFs, and lays out rooms from descriptions. Every
answer is a list of Planwright commands, checked with the engine first; the app shows them as a
suggestion and applies them, as one undo step, only when the designer presses **Apply**.

## Run it

```sh
python -m venv .venv && . .venv/bin/activate
pip install maturin && maturin develop --release -m ../../crates/pw-py/Cargo.toml
pip install -e ".[test]"
planwright-ai                      # http://127.0.0.1:8765
pytest -q
```

In the app: **Assist › Service…** shows whether it is reachable (change the address there).

## Without a model (the default)

- **Photos and scans:** a line finder (OpenCV) straightens the page, evens out shadows, keeps long
  pen strokes, squares them, joins corners and finds doorway gaps. Give the longest wall's length
  for the scale; without it the longest wall is taken as 4 000 mm and the notes say so.
  Windows and written dimensions are not read.
- **CAD PDFs:** walls straight from the PDF's lines (double-line walls become centrelines with
  their thickness), at 1:50 unless a length is given. A scanned PDF has no lines: send it as a
  picture.
- **Descriptions:** rules for room size, kitchen shape (straight, L, U, galley), window, door,
  sink under the window, hob, fridge or tall unit, wall units.

## With a model

Set, in the environment only (never in a file in this repository):

| Variable | |
|---|---|
| `PLANWRIGHT_AI_PROVIDER` | `none` (default), `anthropic`, or `openai` (any OpenAI-style API, including Ollama or LM Studio on your own machine) |
| `PLANWRIGHT_AI_MODEL` | the model's name (Anthropic default: `claude-sonnet-5-5`) |
| `ANTHROPIC_API_KEY` / `PLANWRIGHT_AI_KEY` | the key, where the service needs one |
| `PLANWRIGHT_AI_BASE_URL` | for `openai`, e.g. `http://127.0.0.1:11434/v1` |

With a model, sketches are read by it (written dimensions included) and free sentences become
layouts. Its answer goes through the same engine checks; steps it gets wrong are dropped with a
note, and if nothing usable comes back the rules' answer is used and the notes say so.

## Other settings

`HOST`, `PORT` (127.0.0.1:8765); `PLANWRIGHT_AI_ORIGINS` (browser origins allowed, comma-separated;
the web build's address goes here); `PLANWRIGHT_AI_TOKEN` (require `Authorization: Bearer …`; the app does not send one yet, so use it only when scripts, not the app, call the service).
