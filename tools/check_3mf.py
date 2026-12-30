"""Reads a 3MF back with nothing of ours and says whether it can be printed.

    python3 tools/check_3mf.py body.3mf

Every part has to be closed, face outwards, stand on the plate and lie clear of
the others. Exits 1 when one does not.
"""

import sys
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter

NS = {"m": "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"}


def main():
    with zipfile.ZipFile(sys.argv[1]) as z:
        assert z.testzip() is None
        root = ET.fromstring(z.read("3D/3dmodel.model"))
    unit = root.get("unit")
    moved = {
        i.get("objectid"): [float(v) for v in i.get("transform").split()[9:]]
        for i in root.findall("m:build/m:item", NS)
    }
    boxes, wrong = [], 0
    for o in root.findall("m:resources/m:object", NS):
        at = moved[o.get("id")]
        points = [
            tuple(float(v.get(k)) + d for k, d in zip("xyz", at))
            for v in o.iterfind(".//m:vertex", NS)
        ]
        faces = [tuple(int(t.get(k)) for k in ("v1", "v2", "v3")) for t in o.iterfind(".//m:triangle", NS)]
        sides = Counter()
        volume = 0.0
        for t in faces:
            for a, b in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0])):
                sides[min(a, b), max(a, b)] += 1 if a < b else -1
            (ax, ay, az), (bx, by, bz), (cx, cy, cz) = (points[i] for i in t)
            volume += (
                ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)
            ) / 6
        low, high = ([f(p[k] for p in points) for k in range(3)] for f in (min, max))
        faults = []
        if any(sides.values()):
            faults.append(f"{sum(1 for n in sides.values() if n)} open sides")
        if volume <= 0:
            faults.append("inside out")
        if abs(low[2]) > 1e-3:
            faults.append("off the plate")
        for name, l, h in boxes:
            if all(low[k] < h[k] and l[k] < high[k] for k in (0, 1)):
                faults.append(f"over {name}")
        boxes.append((o.get("name"), low, high))
        wrong += bool(faults)
        size = " × ".join(f"{h - l:.1f}" for l, h in zip(low, high))
        print(f"{o.get('name'):12} {size:22} {volume:9.1f} {unit}³ {', '.join(faults) or 'ok'}")
    plate = [max(b[2][k] for b in boxes) - min(b[1][k] for b in boxes) for k in (0, 1)]
    print(f"{len(boxes)} parts on {plate[0]:.0f} × {plate[1]:.0f}, {wrong} with a fault")
    return 1 if wrong or not boxes else 0


if __name__ == "__main__":
    sys.exit(main())
