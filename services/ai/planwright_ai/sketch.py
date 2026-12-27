"""Walls from a photo or scan of a floor plan, with plain image processing (no model).

It reads drawn lines: pen or pencil sketches on paper, printed plans, screenshots. It does not
read handwritten numbers (a model does that; see ``providers``), so the scale comes from a length
the designer types, or a stated assumption.

Steps: undo the page's perspective if the paper's four corners can be found; even out light and
shadow; keep dark ink; throw away specks and writing (small marks); find straight strokes; then
the shared steps in ``geometry``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

import cv2
import numpy as np

from . import geometry as g

MAX_SIDE = 1600


@dataclass
class SketchResult:
    lines: list[g.Line]
    doors: list[tuple[float, float, g.Line]]
    mm_per_unit: float
    notes: list[str]


def decode(data: bytes) -> np.ndarray:
    img = cv2.imdecode(np.frombuffer(data, np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        raise ValueError("this is not a picture the service can read (PNG or JPEG)")
    h, w = img.shape[:2]
    k = MAX_SIDE / max(h, w)
    if k < 1:
        img = cv2.resize(img, (int(w * k), int(h * k)), interpolation=cv2.INTER_AREA)
    return img


def flatten_page(gray: np.ndarray) -> tuple[np.ndarray, bool]:
    """Finds the sheet of paper (the largest bright four-sided shape) and warps it flat."""
    h, w = gray.shape
    blur = cv2.GaussianBlur(gray, (7, 7), 0)
    _, bright = cv2.threshold(blur, 0, 255, cv2.THRESH_BINARY + cv2.THRESH_OTSU)
    contours, _ = cv2.findContours(bright, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    if not contours:
        return gray, False
    c = max(contours, key=cv2.contourArea)
    area = cv2.contourArea(c)
    if area < 0.25 * h * w or area > 0.98 * h * w:
        return gray, False
    quad = cv2.approxPolyDP(c, 0.02 * cv2.arcLength(c, True), True)
    if len(quad) != 4:
        return gray, False
    pts = quad.reshape(4, 2).astype(np.float32)
    # Order: top-left, top-right, bottom-right, bottom-left.
    s = pts.sum(axis=1)
    d = np.diff(pts, axis=1).ravel()
    tl, br = pts[np.argmin(s)], pts[np.argmax(s)]
    tr, bl = pts[np.argmin(d)], pts[np.argmax(d)]
    width = int(max(np.linalg.norm(tr - tl), np.linalg.norm(br - bl)))
    height = int(max(np.linalg.norm(bl - tl), np.linalg.norm(br - tr)))
    if width < 100 or height < 100:
        return gray, False
    src = np.array([tl, tr, br, bl], np.float32)
    dst = np.array([[0, 0], [width - 1, 0], [width - 1, height - 1], [0, height - 1]], np.float32)
    m = cv2.getPerspectiveTransform(src, dst)
    flat = cv2.warpPerspective(gray, m, (width, height), flags=cv2.INTER_LINEAR, borderValue=255)
    # Lose the paper's own edge.
    pad = max(6, int(0.025 * max(width, height)))
    return flat[pad:-pad, pad:-pad], True


def ink_mask(gray: np.ndarray) -> np.ndarray:
    """Dark strokes as white on black, with lighting evened out and small marks removed."""
    h, w = gray.shape
    k = max(31, (min(h, w) // 12) | 1)
    background = cv2.medianBlur(gray, k if k % 2 else k + 1)
    norm = cv2.divide(gray, background, scale=255)
    _, ink = cv2.threshold(norm, 0, 255, cv2.THRESH_BINARY_INV + cv2.THRESH_OTSU)
    ink = cv2.morphologyEx(ink, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8))
    # Writing and specks: components whose whole extent is small.
    n, labels, stats, _ = cv2.connectedComponentsWithStats(ink, connectivity=8)
    diag = math.hypot(h, w)
    keep = np.zeros(n, bool)
    for i in range(1, n):
        x, y, bw, bh, area = stats[i]
        keep[i] = max(bw, bh) >= 0.05 * diag
    return np.where(keep[labels], 255, 0).astype(np.uint8)


def strokes(mask: np.ndarray) -> list[g.Seg]:
    """Straight strokes along the middle of the ink (the mask thinned to one pixel)."""
    h, w = mask.shape
    diag = math.hypot(h, w)
    # The middle of the stroke, widened a little so a wobbly pen line still reads as straight.
    thin = cv2.dilate(_thin(mask), np.ones((3, 3), np.uint8))
    found = cv2.HoughLinesP(
        thin,
        rho=2,
        theta=np.pi / 360,
        threshold=max(20, int(0.02 * diag)),
        minLineLength=int(0.04 * diag),
        maxLineGap=int(0.02 * diag),
    )
    out = []
    if found is not None:
        for x1, y1, x2, y2 in found.reshape(-1, 4):
            out.append(g.Seg((float(x1), float(y1)), (float(x2), float(y2))))
    return out


def _thin(mask: np.ndarray) -> np.ndarray:
    """Morphological skeleton (erode and open repeatedly); enough for straight strokes."""
    skel = np.zeros_like(mask)
    img = mask.copy()
    k = cv2.getStructuringElement(cv2.MORPH_CROSS, (3, 3))
    for _ in range(64):
        eroded = cv2.erode(img, k)
        opened = cv2.dilate(eroded, k)
        skel = cv2.bitwise_or(skel, cv2.subtract(img, opened))
        img = eroded
        if not cv2.countNonZero(img):
            break
    return skel


def read_sketch(data: bytes, known_longest_mm: float | None) -> SketchResult:
    notes: list[str] = []
    img = decode(data)
    gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
    gray, flattened = flatten_page(gray)
    if flattened:
        notes.append("Found the sheet of paper and straightened it.")
    mask = ink_mask(gray)
    segs = strokes(mask)
    h, w = mask.shape
    diag = math.hypot(h, w)
    if not segs:
        return SketchResult([], [], 1.0, notes + ["No straight lines found: is the plan drawn in a dark pen on light paper?"])
    turn = g.dominant_angle(segs)
    if abs(turn) > 0.5:
        centre = (w / 2, h / 2)
        segs = [g.Seg(g.rotate(s.a, -turn, centre), g.rotate(s.b, -turn, centre)) for s in segs]
        notes.append(f"The drawing was turned {turn:.0f}°; walls are squared to it.")
    lines = g.axis_lines(segs, tol_deg=12, min_len=0.03 * diag)
    # A pen stroke is a few pixels wide: strokes within ~1 % of the page are one line; small
    # breaks in a stroke close.
    strokes_only = g.merge(lines, offset_tol=0.012 * diag, gap_tol=0.015 * diag)
    if not strokes_only:
        return SketchResult([], [], 1.0, notes + ["No walls found."])
    # The scale and the joined walls depend on each other (a wall broken by a doorway is two
    # strokes until the scale says how big a doorway is): settle both together.
    mm_per_unit = 0.0
    lines = strokes_only
    for _ in range(4):
        longest = max(l.length for l in lines)
        new = (known_longest_mm or 4000.0) / longest
        if mm_per_unit and abs(new - mm_per_unit) <= 0.002 * mm_per_unit:
            break
        mm_per_unit = new
        lines = g.merge(strokes_only, offset_tol=0.012 * diag, gap_tol=1500 / mm_per_unit)
        lines = g.connect(lines, tol=max(0.03 * diag, 450 / mm_per_unit))
    if not known_longest_mm:
        notes.append(
            "No scale given: the longest wall was taken as 4 000 mm. Type its real length when importing, or correct the walls afterwards."
        )
    doors = []
    for l in lines:
        for centre, width in g.doorways(l, 600 / mm_per_unit, 1500 / mm_per_unit):
            doors.append((centre, width, l))
    tidy = g.tidy(lines, mm_per_unit)
    # Doorways in mm, matched to the tidied lines.
    doors_mm = []
    for centre, width, l in doors:
        for t in tidy:
            if t.horizontal == l.horizontal and abs(t.offset - l.offset * mm_per_unit) <= 20:
                doors_mm.append((centre * mm_per_unit, width * mm_per_unit, t))
                break
    notes.append("Windows are not read from sketches; add them with the Window tool.")
    return SketchResult(tidy, doors_mm, mm_per_unit, notes)
