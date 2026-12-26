# Stage 6 report: cut list, sheet layouts, bill of materials and quote

## What was built

- **Schema 4** (`pw-doc`): a design carries its production settings and price list (`production`: sheet size, saw kerf, edge trim, banding allowance, `prices`). Version 3 files open with the standard 2440 × 1220 mm sheet, 4 mm kerf, 10 mm trim, 30 mm banding allowance and an empty price list. Rule 14 checks the settings (sizes in range, no negative prices, percentages 0–100, a three-letter currency, one price per board and thickness). Materials gained `grain` (unset means "if it has a picture"; the built-in veneers have one).
- **`pw-cutlist` (new crate, layer 3)**:
  - `cut_list`: every board part of every cabinet (carcass, back, fronts, plinths, drawer boxes; not worktops or furniture), grouped by material and thickness, identical parts merged into rows with their names, cabinets, size, quantity, banded edges (L1 L2 W1 W2) and holes. Parts drilled differently stay in separate rows.
  - `nest`: guillotine packing on sheets, so every cut runs edge to edge on a panel saw. Kerf between parts, trim on every edge. Grained boards keep every part's length along the sheet; plain ones may turn a part. Several orders, fits and split rules plus a fixed set of shuffled orders are tried, and the layout with the fewest sheets wins (the same every time). A part bigger than the sheet is named, never dropped.
  - `bom`: sheets per board and thickness, edge banding per material (with the allowance on every edge, metres rounded up to the centimetre), worktops per material by length, hinges, runner pairs, handles and shelf pins counted from the parts.
  - `quote`: each line is quantity × unit price, rounded half up to a whole currency unit; markup on the subtotal; VAT on subtotal plus markup. Lines without a price are listed and left out of the total, never guessed.
  - CSV for the cut list (panel-optimiser column order), the bill of materials and the quote.
- **PDF tables** (`pw-drawings`): a sheet can be a table instead of a drawing; long tables run over pages with the header repeated. Numbers in Plex Mono, right-aligned.
- **Commands**: `production.set`, `price.set` (upsert by entry, `null` removes), `price.list`, `price.import` (file or inline list; a workshop keeps one list and reuses it), `price.export`, `cutlist.get`, `quote.get`, `export.cutlist` / `export.bom` / `export.quote` (CSV), `export.production` (PDF pack: cut list, one page per sheet layout, bill of materials, quote). The CLI takes `--production`, `--cutlist`, `--bom`, `--quote`.
- **The "Cut list & quote" view** in the app: Cut list, Sheets (drawn to scale, hover a part for its name, size and cabinets), Quote (missing prices named in red), and Prices and settings (sheet, kerf, trim, allowance; a price for every board, banding and worktop the design uses, hardware, labour, markup and VAT; empty means no price). "Use a price list…" and "Save price list" move a list between designs. Exports from the same bar.
- `examples/price-list.sample.json`: every price is 1. It only shows the shape of a list. **TODO(Lenny): replace with your suppliers' prices.**

## How the checkpoint was verified

| Checkpoint | Evidence |
|---|---|
| Cut list totals equal the sum of parts | `the_cut_list_adds_up_to_the_parts`: part count, total area (mm², exact) and banded length equal those of every board part `pw-parametric` makes. Through the commands, `the_cut_list_quote_and_pack_agree`. |
| Nesting never overlaps parts or ignores grain | `nesting_never_overlaps_turns_grain_or_leaves_a_part_out`: every part placed exactly once, inside the trimmed sheet, at least one kerf from every other part, grained parts never turned, and every sheet can be cut with straight edge-to-edge cuts (a recursive guillotine check). `a_part_bigger_than_the_sheet_is_named_not_dropped`. |
| A quote reproduces by hand | `a_quote_reproduces_by_hand` works out two base units, a worktop, banding (every edge listed by hand), hinges, handles, pins, assembly, 20 % markup and 16 % VAT from first principles and gets the same subtotal, markup, VAT and total as the quote; the unpriced line is named. `rounding_is_half_up` pins the rounding rule. |

The example kitchen (17 cabinets) gives 157 parts on 19 sheets; the whole export, PDF included, takes under 0.1 s (release build); full 18 mm white sheets are 84–92 % used.

**Tests added:** pw-cutlist 6, pw-doc 2 (production defaults and checks), pw-engine `production.rs` 4 (prices in and out, refusals change nothing, cut list / quote / pack agree, version 3 files open), pw-drawings 1 (long tables paginate). `cargo xtask ci` passes.

![Cut list in the app](img/stage6-cut-list.png)

![Sheet layouts](img/stage6-sheets.png)

![Quote](img/stage6-quote.png)

![Prices and settings](img/stage6-prices.png)

![Production pack: a sheet layout](img/stage6-pack-sheet.png)

![Production pack: quote](img/stage6-pack-quote.png)

## Known gaps

- **Real prices.** The sample list is all ones. Your prices go in through the Prices tab or `price.import`.
- **Nesting is good, not optimal.** Guillotine layouts with a fixed search; a commercial optimiser may save a sheet on mixed jobs (the 6 mm backs in the example take 5 sheets where the area alone would allow 4). Offcuts are not tracked between jobs.
- **One sheet size for every board.** A supplier selling 2800 × 2070 boards of one material needs a per-material size.
- **Banding thickness and colour** are not separate choices: banding matches its board.
- **No sales tax rules beyond one VAT rate**, no discounts, no deposits or payment terms on the quote.
- **Worktops are priced by length only**, not by cut-outs (sink, hob) or joints.
- The CSV is generic; specific optimiser formats (CutRite, OptiCut, a CNC's own) would need their exact column sets.
