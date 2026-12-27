"""Line segments (from a photo, a scan or a PDF) to straight walls.

The steps are the same for every source:

1. find the drawing's main direction and turn it square to the page (sketches are rarely straight);
2. snap near-horizontal and near-vertical strokes to exact axes, drop the rest (short ticks,
   writing, arcs);
3. merge strokes that lie on one line (a wall drawn in two goes, or both sides of a thick pen line)
   and close small gaps;
4. note larger gaps between two pieces of one line: those are doorways;
5. extend or trim ends to meet the walls they almost touch, so corners and T-junctions close.

Units here are whatever the source uses (pixels or PDF points); ``to_mm`` turns them into
millimetres at the end.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

Point = tuple[float, float]


@dataclass
class Seg:
    a: Point
    b: Point

    @property
    def length(self) -> float:
        return math.dist(self.a, self.b)

    @property
    def angle(self) -> float:
        """Direction in degrees, 0–180."""
        return math.degrees(math.atan2(self.b[1] - self.a[1], self.b[0] - self.a[0])) % 180.0


@dataclass
class Line:
    """An axis line: horizontal (``horizontal``) at ``offset`` (y), from ``lo`` to ``hi`` along x;
    or vertical at x = ``offset``, from ``lo`` to ``hi`` along y."""

    horizontal: bool
    offset: float
    lo: float
    hi: float
    weight: float = 0.0
    # Pieces before merging, to find doorway gaps.
    pieces: list[tuple[float, float]] = field(default_factory=list)
    # Wall thickness found from a pair of parallel faces (in source units), if any.
    thickness: float | None = None

    @property
    def length(self) -> float:
        return self.hi - self.lo

    def ends(self) -> tuple[Point, Point]:
        if self.horizontal:
            return (self.lo, self.offset), (self.hi, self.offset)
        return (self.offset, self.lo), (self.offset, self.hi)


def dominant_angle(segs: list[Seg]) -> float:
    """The drawing's rotation (degrees, −45 to 45): where long strokes agree, modulo 90°."""
    bins = [0.0] * 90
    for s in segs:
        k = int(round(s.angle)) % 90
        for d, w in ((-1, 0.5), (0, 1.0), (1, 0.5)):
            bins[(k + d) % 90] += s.length * w
    best = max(range(90), key=lambda i: bins[i])
    return best if best < 45 else best - 90


def rotate(p: Point, deg: float, about: Point = (0.0, 0.0)) -> Point:
    r = math.radians(deg)
    x, y = p[0] - about[0], p[1] - about[1]
    return (about[0] + x * math.cos(r) - y * math.sin(r), about[1] + x * math.sin(r) + y * math.cos(r))


def axis_lines(segs: list[Seg], tol_deg: float = 10.0, min_len: float = 0.0) -> list[Line]:
    """Snaps strokes within ``tol_deg`` of an axis to that axis; others are dropped."""
    out: list[Line] = []
    for s in segs:
        if s.length < min_len:
            continue
        ang = s.angle
        if min(ang, 180 - ang) <= tol_deg:
            y = (s.a[1] + s.b[1]) / 2
            lo, hi = sorted((s.a[0], s.b[0]))
            out.append(Line(True, y, lo, hi, s.length, [(lo, hi)]))
        elif abs(ang - 90) <= tol_deg:
            x = (s.a[0] + s.b[0]) / 2
            lo, hi = sorted((s.a[1], s.b[1]))
            out.append(Line(False, x, lo, hi, s.length, [(lo, hi)]))
    return out


def merge(lines: list[Line], offset_tol: float, gap_tol: float) -> list[Line]:
    """Joins lines on (nearly) the same axis whose extents overlap or nearly touch. The offset is
    the length-weighted mean; pieces are kept for doorway detection."""
    out: list[Line] = []
    for horizontal in (True, False):
        group = sorted((l for l in lines if l.horizontal == horizontal), key=lambda l: l.offset)
        # Cluster by offset first.
        clusters: list[list[Line]] = []
        for l in group:
            if clusters and abs(l.offset - _mean_offset(clusters[-1])) <= offset_tol:
                clusters[-1].append(l)
            else:
                clusters.append([l])
        for c in clusters:
            off = _mean_offset(c)
            spans = sorted((l.lo, l.hi, l.weight, l.pieces or [(l.lo, l.hi)]) for l in c)
            cur: list[float] | None = None
            pieces: list[tuple[float, float]] = []
            for lo, hi, w, own in spans:
                if cur is not None and lo <= cur[1] + gap_tol:
                    cur[1] = max(cur[1], hi)
                    cur[2] += w
                    pieces.extend(own)
                else:
                    if cur is not None:
                        out.append(Line(horizontal, off, cur[0], cur[1], cur[2], _union(pieces)))
                    cur = [lo, hi, w]
                    pieces = list(own)
            if cur is not None:
                out.append(Line(horizontal, off, cur[0], cur[1], cur[2], _union(pieces)))
    return out


def _mean_offset(c: list[Line]) -> float:
    w = sum(max(l.weight, 1e-9) for l in c)
    return sum(l.offset * max(l.weight, 1e-9) for l in c) / w


def _union(pieces: list[tuple[float, float]]) -> list[tuple[float, float]]:
    out: list[list[float]] = []
    for lo, hi in sorted(pieces):
        if out and lo <= out[-1][1]:
            out[-1][1] = max(out[-1][1], hi)
        else:
            out.append([lo, hi])
    return [(a, b) for a, b in out]


def pair_faces(lines: list[Line], min_gap: float, max_gap: float) -> list[Line]:
    """Two parallel faces of one wall (a double-line drawing) become one centreline with a
    thickness. A face pairs with its nearest parallel neighbour within the gap range that overlaps
    it by most of the shorter one's length."""
    used: set[int] = set()
    out: list[Line] = []
    order = sorted(range(len(lines)), key=lambda i: -lines[i].length)
    for i in order:
        if i in used:
            continue
        a = lines[i]
        best = None
        for j in order:
            if j == i or j in used:
                continue
            b = lines[j]
            if b.horizontal != a.horizontal:
                continue
            gap = abs(b.offset - a.offset)
            if not (min_gap <= gap <= max_gap):
                continue
            overlap = min(a.hi, b.hi) - max(a.lo, b.lo)
            if overlap < 0.6 * min(a.length, b.length):
                continue
            if best is None or gap < best[1]:
                best = (j, gap)
        if best is None:
            out.append(a)
            used.add(i)
            continue
        j, gap = best
        b = lines[j]
        used.update((i, j))
        out.append(
            Line(
                a.horizontal,
                (a.offset + b.offset) / 2,
                min(a.lo, b.lo),
                max(a.hi, b.hi),
                a.weight + b.weight,
                _union(a.pieces + b.pieces),
                thickness=gap,
            )
        )
    return out


def doorways(line: Line, min_gap: float, max_gap: float) -> list[tuple[float, float]]:
    """Gaps between pieces of one line that are the size of a door: (centre, width)."""
    out = []
    for (_, hi), (lo, _) in zip(line.pieces, line.pieces[1:]):
        g = lo - hi
        if min_gap <= g <= max_gap:
            out.append(((lo + hi) / 2, g))
    return out


def connect(lines: list[Line], tol: float) -> list[Line]:
    """Extends or trims each end to a perpendicular line it nearly reaches, so walls meet. Twice:
    a wall extended in the first pass can then catch the overshooting end of the other."""
    for _ in range(2):
        _connect_once(lines, tol)
    return [l for l in lines if l.length > tol]


def _connect_once(lines: list[Line], tol: float) -> None:
    for l in lines:
        for end in ("lo", "hi"):
            v = getattr(l, end)
            best = None
            for m in lines:
                if m.horizontal == l.horizontal:
                    continue
                # m crosses l's axis at m.offset (along l); l sits at l.offset (along m).
                if not (m.lo - tol <= l.offset <= m.hi + tol):
                    continue
                d = abs(m.offset - v)
                if d <= tol and (best is None or d < best[1]):
                    best = (m.offset, d)
            if best is not None:
                setattr(l, end, best[0])


def tidy(lines: list[Line], unit_mm: float, round_to: float = 10.0) -> list[Line]:
    """Rounds offsets and ends (in mm) so walls that meet share exact coordinates."""
    def r(v: float) -> float:
        return round(v * unit_mm / round_to) * round_to

    out = []
    for l in lines:
        out.append(
            Line(
                l.horizontal,
                r(l.offset),
                r(l.lo),
                r(l.hi),
                l.weight,
                [(r(a), r(b)) for a, b in l.pieces],
                None if l.thickness is None else l.thickness * unit_mm,
            )
        )
    return [l for l in out if l.hi - l.lo >= 100]
