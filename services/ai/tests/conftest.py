"""Test drawings made here, so every test knows the true plan.

``hand_sketch`` draws a plan the way a person would on paper and photographs it badly: wobbly pen
lines of uneven weight, overshooting corners, handwritten-looking dimensions, the page turned a few
degrees and seen at an angle on a darker desk, a shadow across it, noise and JPEG compression.
"""

from __future__ import annotations

import math
import random
import sys
from pathlib import Path

import cv2
import numpy as np
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

# The true plan, in mm: a 6000 × 4000 flat split by a wall at x = 3500 with a 900 mm doorway in
# it, and a 1000 mm entrance gap in the bottom wall.
TRUE_WALLS = [
    ((0, 0), (6000, 0)),
    ((6000, 0), (6000, 4000)),
    ((0, 4000), (6000, 4000)),
    ((0, 0), (0, 4000)),
    ((3500, 0), (3500, 4000)),
]
TRUE_DOORS = [((3500, 1450), 900), ((1200, 4000), 1000)]


def _wobbly(img, a, b, rng, weight, shade):
    n = max(8, int(math.dist(a, b) / 25))
    amp = rng.uniform(1.0, 2.5)
    phase = rng.uniform(0, 6.28)
    pts = []
    for i in range(n + 1):
        t = i / n
        x = a[0] + (b[0] - a[0]) * t
        y = a[1] + (b[1] - a[1]) * t
        # Sideways wobble.
        dx, dy = b[0] - a[0], b[1] - a[1]
        L = math.hypot(dx, dy) or 1
        nx, ny = -dy / L, dx / L
        off = amp * math.sin(phase + t * rng.uniform(4, 9)) + rng.gauss(0, 0.5)
        pts.append((x + nx * off, y + ny * off))
    pts = np.array(pts, np.int32)
    cv2.polylines(img, [pts], False, shade, weight, cv2.LINE_AA)


def draw_sketch(seed: int = 3, px_per_mm: float = 0.13) -> bytes:
    rng = random.Random(seed)
    margin = 140
    w = int(6000 * px_per_mm) + 2 * margin
    h = int(4000 * px_per_mm) + 2 * margin
    paper = np.full((h, w), 236, np.uint8)
    paper = (paper + np.random.default_rng(seed).normal(0, 3, paper.shape)).clip(0, 255).astype(np.uint8)
    P = lambda x, y: (margin + x * px_per_mm, margin + y * px_per_mm)  # noqa: E731
    pieces = []
    gaps = {
        ((3500, 0), (3500, 4000)): [(1000, 1900)],
        ((0, 4000), (6000, 4000)): [(700, 1700)],
    }
    for a, b in TRUE_WALLS:
        horizontal = a[1] == b[1]
        lo, hi = (a[0], b[0]) if horizontal else (a[1], b[1])
        cuts = gaps.get((a, b), [])
        edges = [lo] + [v for g in cuts for v in g] + [hi]
        for s, e in zip(edges[0::2], edges[1::2]):
            # People overshoot corners a little.
            s2 = s - (rng.uniform(40, 160) if s == lo else 0)
            e2 = e + (rng.uniform(40, 160) if e == hi else 0)
            if horizontal:
                pieces.append((P(s2, a[1]), P(e2, a[1])))
            else:
                pieces.append((P(a[0], s2), P(a[0], e2)))
    for a, b in pieces:
        _wobbly(paper, a, b, rng, rng.choice([3, 4, 5]), rng.randint(25, 60))
    # Door swings: quarter arcs, thin.
    cv2.ellipse(paper, tuple(int(v) for v in P(3500, 1000)), (int(900 * px_per_mm),) * 2, 0, 0, 90, 90, 2, cv2.LINE_AA)
    # Dimensions and labels, as handwriting.
    for text, at in (("6000", (2600, -300)), ("4000", (-700, 2000)), ("Kitchen", (1200, 1800)), ("Bed", (4500, 1800))):
        cv2.putText(paper, text, tuple(int(v) for v in P(*at)), cv2.FONT_HERSHEY_SCRIPT_SIMPLEX, 0.9, 60, 2, cv2.LINE_AA)
    # Turn the page, then photograph it at an angle on a desk.
    m = cv2.getRotationMatrix2D((w / 2, h / 2), 4.0, 1.0)
    paper = cv2.warpAffine(paper, m, (w, h), borderValue=236)
    W, H = w + 400, h + 400
    desk = np.full((H, W), 95, np.uint8)
    src = np.float32([[0, 0], [w, 0], [w, h], [0, h]])
    dst = np.float32([[230, 180], [W - 170, 230], [W - 210, H - 160], [180, H - 210]])
    k = cv2.getPerspectiveTransform(src, dst)
    warped = cv2.warpPerspective(paper, k, (W, H), borderValue=0)
    mask = cv2.warpPerspective(np.full((h, w), 255, np.uint8), k, (W, H))
    photo = np.where(mask > 0, warped, desk).astype(np.float32)
    # A soft shadow across one side.
    xs = np.linspace(0, 1, W)[None, :]
    photo *= 0.72 + 0.28 * np.clip(xs * 1.6, 0, 1)
    photo += np.random.default_rng(seed + 1).normal(0, 4, photo.shape)
    photo = cv2.cvtColor(photo.clip(0, 255).astype(np.uint8), cv2.COLOR_GRAY2BGR)
    ok, buf = cv2.imencode(".jpg", photo, [cv2.IMWRITE_JPEG_QUALITY, 72])
    assert ok
    return buf.tobytes()


@pytest.fixture
def hand_sketch() -> bytes:
    return draw_sketch()


def draw_pdf(double: bool = True) -> bytes:
    """The same plan as a CAD PDF at 1:50: both faces of 100 mm walls (or centrelines), doorway
    gaps, door swing arcs and some text."""
    import io

    from reportlab.lib.pagesizes import A3, landscape
    from reportlab.pdfgen import canvas

    buf = io.BytesIO()
    c = canvas.Canvas(buf, pagesize=landscape(A3))
    pw, ph = landscape(A3)
    k = 72 / 25.4 / 50  # mm on site → points on paper at 1:50
    ox, oy = 120, ph - 120

    def line(x0, y0, x1, y1):
        c.line(ox + x0 * k, oy - y0 * k, ox + x1 * k, oy - y1 * k)

    gaps = {4: [(1000, 1900)], 2: [(700, 1700)]}
    for i, (a, b) in enumerate(TRUE_WALLS):
        horizontal = a[1] == b[1]
        lo, hi = (a[0], b[0]) if horizontal else (a[1], b[1])
        cuts = gaps.get(i, [])
        edges = [lo] + [v for g in cuts for v in g] + [hi]
        for s, e in zip(edges[0::2], edges[1::2]):
            faces = (-50, 50) if double else (0,)
            for f in faces:
                # Faces run on to the outer corners.
                s2 = s - (50 if s == lo and double else 0)
                e2 = e + (50 if e == hi and double else 0)
                if horizontal:
                    line(s2, a[1] + f, e2, a[1] + f)
                else:
                    line(a[0] + f, s2, a[0] + f, e2)
    c.arc(ox + (3500 - 900) * k, oy - (1000 + 900) * k, ox + (3500 + 900) * k, oy - (1000 - 900) * k, 0, 90)
    c.drawString(ox + 2000 * k, oy + 20, "Ground floor plan 1:50")
    c.showPage()
    c.save()
    return buf.getvalue()
