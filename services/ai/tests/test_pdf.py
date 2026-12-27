from __future__ import annotations

import math

from conftest import TRUE_DOORS, TRUE_WALLS, draw_pdf

from planwright_ai.pdfplan import read_pdf


def _match(lines, tol):
    # The PDF's own origin is the page corner: compare from the plan's top-left.
    ends = [l.ends() for l in lines]
    x0 = min(min(a[0], b[0]) for a, b in ends)
    y0 = min(min(a[1], b[1]) for a, b in ends)
    found = [((a[0] - x0, a[1] - y0), (b[0] - x0, b[1] - y0)) for a, b in ends]
    return [
        (a, b)
        for a, b in TRUE_WALLS
        if not any(
            (math.dist(a, f[0]) <= tol and math.dist(b, f[1]) <= tol) or (math.dist(a, f[1]) <= tol and math.dist(b, f[0]) <= tol)
            for f in found
        )
    ]


def test_a_double_line_cad_pdf_gives_centrelines_with_thickness_and_doorways():
    r = read_pdf(draw_pdf(double=True), known_longest_mm=None, scale=50)
    assert not _match(r.lines, tol=15), [l.ends() for l in r.lines]
    assert all(l.thickness is not None and abs(l.thickness - 100) <= 5 for l in r.lines), [l.thickness for l in r.lines]
    for at, width in TRUE_DOORS:
        assert any(abs(w - width) <= 20 for _, w, _ in r.doors), r.doors


def test_a_single_line_pdf_and_a_known_length():
    r = read_pdf(draw_pdf(double=False), known_longest_mm=6000)
    assert not _match(r.lines, tol=15), [l.ends() for l in r.lines]
    assert all(l.thickness is None for l in r.lines)
