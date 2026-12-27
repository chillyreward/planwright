"""Walls from a PDF drawn in CAD: its lines are real geometry, so no image processing is needed.

Lines, rectangles and polylines are read with pdfminer.six. Text is ignored. Plans drawn with both
faces of every wall (double lines) become centrelines with the thickness between the faces;
plans drawn with single lines become walls of the default thickness.

Scale: a length the designer knows (the longest wall), or the drawing's scale (1:50 by default),
from PDF points (1/72 inch).
"""

from __future__ import annotations

import io
import math
from dataclasses import dataclass

from pdfminer.high_level import extract_pages
from pdfminer.layout import LTCurve, LTFigure, LTLine, LTRect

from . import geometry as g

PT_MM = 25.4 / 72.0


@dataclass
class PdfResult:
    lines: list[g.Line]
    doors: list[tuple[float, float, g.Line]]
    mm_per_unit: float
    notes: list[str]


def _segments(page) -> list[g.Seg]:
    out: list[g.Seg] = []
    height = page.height

    def flip(p):
        # PDF y runs up; the plan's runs down.
        return (float(p[0]), float(height - p[1]))

    def walk(obj):
        if isinstance(obj, LTFigure):
            for o in obj:
                walk(o)
        elif isinstance(obj, LTRect):
            x0, y0, x1, y1 = obj.bbox
            pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
            for a, b in zip(pts, pts[1:] + pts[:1]):
                out.append(g.Seg(flip(a), flip(b)))
        elif isinstance(obj, (LTLine, LTCurve)):
            pts = list(obj.pts)
            for a, b in zip(pts, pts[1:]):
                out.append(g.Seg(flip(a), flip(b)))

    for obj in page:
        walk(obj)
    return out


def read_pdf(data: bytes, known_longest_mm: float | None, scale: float = 50.0) -> PdfResult:
    notes: list[str] = []
    pages = list(extract_pages(io.BytesIO(data), maxpages=1))
    if not pages:
        raise ValueError("this PDF has no pages")
    segs = _segments(pages[0])
    if not segs:
        raise ValueError("no lines in this PDF: is it a scan? Send it as a picture instead")
    diag = math.hypot(pages[0].width, pages[0].height)
    turn = g.dominant_angle([s for s in segs if s.length > 0.02 * diag])
    if abs(turn) > 0.5:
        segs = [g.Seg(g.rotate(s.a, -turn), g.rotate(s.b, -turn)) for s in segs]
        notes.append(f"The drawing is turned {turn:.0f}°; walls are squared to it.")
    lines = g.axis_lines(segs, tol_deg=2, min_len=0.01 * diag)
    lines = g.merge(lines, offset_tol=0.3, gap_tol=0.5)
    longest = max((l.length for l in lines), default=0.0)
    if longest <= 0:
        raise ValueError("no straight walls found in this PDF")
    if known_longest_mm:
        mm_per_unit = known_longest_mm / longest
    else:
        mm_per_unit = PT_MM * scale
        notes.append(f"Read at 1:{scale:.0f}. If the walls come out the wrong size, give the longest wall's length.")
    # Both faces of a wall: 50–400 mm apart.
    paired = g.pair_faces(lines, 50 / mm_per_unit, 400 / mm_per_unit)
    if any(l.thickness for l in paired):
        notes.append("Walls drawn with both faces: thickness taken from the drawing.")
    lines = g.merge(paired, offset_tol=60 / mm_per_unit, gap_tol=1500 / mm_per_unit)
    for l in lines:
        # merge() drops thickness: keep the thickest face pair on that line.
        l.thickness = max((p.thickness or 0 for p in paired if p.horizontal == l.horizontal and abs(p.offset - l.offset) <= 60 / mm_per_unit and p.lo >= l.lo - 1 and p.hi <= l.hi + 1), default=0) or None
    lines = g.connect(lines, tol=400 / mm_per_unit)
    doors = []
    for l in lines:
        for centre, width in g.doorways(l, 600 / mm_per_unit, 1500 / mm_per_unit):
            doors.append((centre, width, l))
    tidy = g.tidy(lines, mm_per_unit)
    doors_mm = []
    for centre, width, l in doors:
        for t in tidy:
            if t.horizontal == l.horizontal and abs(t.offset - l.offset * mm_per_unit) <= 20:
                doors_mm.append((centre * mm_per_unit, width * mm_per_unit, t))
                break
    # Lines shorter than a wall (door leaves, swing arcs, window marks) were dropped.
    return PdfResult(tidy, doors_mm, mm_per_unit, notes)
