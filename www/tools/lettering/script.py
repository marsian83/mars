import json
import math
import re
import sys
import xml.etree.ElementTree as ET

SVG = "{http://www.w3.org/2000/svg}"
STEP = 7.0
JOIN = 60.0


def glyph_table(path):
    root = ET.parse(path).getroot()
    font = root.find(f".//{SVG}font")
    face = root.find(f".//{SVG}font-face")
    default = float(font.get("horiz-adv-x", "500"))
    glyphs = {}
    for glyph in root.iter(f"{SVG}glyph"):
        char = glyph.get("unicode")
        if char:
            glyphs[char] = (glyph.get("d") or "", float(glyph.get("horiz-adv-x", default)))
    return glyphs, float(face.get("ascent")), float(face.get("descent"))


def cubic(p0, p1, p2, p3, t):
    u = 1 - t
    return (
        u * u * u * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t * t * t * p3[0],
        u * u * u * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t * t * t * p3[1],
    )


def subpaths(d):
    pieces = []
    for chunk in re.split(r"(?=M)", d):
        if not chunk.strip():
            continue
        numbers = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?", chunk)]
        start = (numbers[0], numbers[1])
        points = [start]
        rest = numbers[2:]
        current = start
        for i in range(0, len(rest), 6):
            c1, c2, end = (rest[i], rest[i + 1]), (rest[i + 2], rest[i + 3]), (rest[i + 4], rest[i + 5])
            hull = math.dist(current, c1) + math.dist(c1, c2) + math.dist(c2, end)
            steps = max(2, math.ceil(hull / STEP))
            for s in range(1, steps + 1):
                points.append(cubic(current, c1, c2, end, s / steps))
            current = end
        pieces.append(points)
    return pieces


def resample(points):
    out = [points[0]]
    carry = 0.0
    for a, b in zip(points, points[1:]):
        length = math.dist(a, b)
        while carry + STEP <= length:
            carry += STEP
            t = carry / length
            out.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
        carry -= length
    if math.dist(out[-1], points[-1]) > 1:
        out.append(points[-1])
    return out


def pressures(points):
    raw = []
    for i, point in enumerate(points):
        a = points[max(0, i - 2)]
        b = points[min(len(points) - 1, i + 2)]
        dx, dy = b[0] - a[0], b[1] - a[1]
        length = math.hypot(dx, dy) or 1
        down = dy / length
        t = min(1, max(0, (down + 0.15) / 1.0))
        raw.append(0.18 + 0.82 * t * t * (3 - 2 * t))
    smooth = []
    for i in range(len(raw)):
        window = raw[max(0, i - 4) : i + 5]
        smooth.append(sum(window) / len(window))
    return smooth


def build(font_path, word, tracking, late_rules):
    glyphs, ascent, descent = glyph_table(font_path)
    main, late = [], []
    x = 0.0
    seen = {}
    for char in word:
        d, advance = glyphs[char]
        index = seen.get(char, 0)
        seen[char] = index + 1
        for piece_index, piece in enumerate(subpaths(d)):
            placed = [(px + x, -py) for px, py in piece]
            if piece_index in late_rules.get(char, ()):
                late.append(placed)
            elif main and math.dist(main[-1][-1], placed[0]) < JOIN:
                main[-1].extend(placed[1:])
            else:
                main.append(placed)
        x += advance + tracking
    strokes = main + late
    xs = [p[0] for s in strokes for p in s]
    ys = [p[1] for s in strokes for p in s]
    left, top = min(xs), min(ys)
    encoded = []
    for stroke in strokes:
        points = resample(stroke)
        flat = []
        for (px, py), pressure in zip(points, pressures(points)):
            flat += [round(px - left), round(py), round(pressure * 100)]
        encoded.append(flat)
    return {
        "width": round(max(xs) - left),
        "top": round(top),
        "bottom": round(max(ys)),
        "late": len(late),
        "strokes": encoded,
    }


if __name__ == "__main__":
    font_path, word, tracking, out = sys.argv[1:5]
    data = build(font_path, word, float(tracking), {"t": (1,), "i": (1,)})
    with open(out, "w") as file:
        json.dump(data, file, separators=(",", ":"))
