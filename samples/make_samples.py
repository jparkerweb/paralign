"""Writes the small sample files used to try Paralign out, and sets every sample's date.

Git doesn't keep file dates, so run this once after cloning (from the top folder of the project):

    python samples/make_samples.py

Without it the folder comparison can't show which side is newer.
"""
import os
from datetime import datetime

NEW = datetime(2026, 5, 4, 9, 30).timestamp()
OLD = NEW - 86400 * 9
L, R = "samples/before/", "samples/after/"


def put(path, data, ts):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data if isinstance(data, bytes) else data.encode())
    os.utime(path, (ts, ts))


raw = bytes((i * 37 + i // 7) % 256 for i in range(900))
put(L + "data.bin", raw, OLD)
put(R + "data.bin", raw[:200] + b"INSERTED" + raw[200:500] + b"\0\0" + raw[502:], NEW)

base = "title\nalpha\nbeta\ngamma\ndelta\nepsilon\nzeta\nend\n"
put("samples/merge/base.txt", base, OLD)
put("samples/merge/left.txt", base.replace("alpha", "alpha from left").replace("delta", "delta left"), NEW)
put("samples/merge/right.txt", base.replace("zeta", "zeta right").replace("delta", "delta right") + "extra\n", NEW)


def bmp(w, h, at):
    rows = b"".join(
        b"".join(bytes(reversed(at(x, y))) for x in range(w)) + b"\0" * (-w * 3 % 4) for y in reversed(range(h))
    )
    head = b"BM" + (54 + len(rows)).to_bytes(4, "little") + bytes(4) + (54).to_bytes(4, "little")
    info = (40).to_bytes(4, "little") + w.to_bytes(4, "little") + h.to_bytes(4, "little")
    info += (1).to_bytes(2, "little") + (24).to_bytes(2, "little") + bytes(24)
    return head + info + rows


def scene(changed):
    def at(x, y):
        if (x - 80) ** 2 + (y - 100) ** 2 < 1600:
            return (230, 150, 60)
        if changed and (x - 235) ** 2 + (y - 85) ** 2 < 1200:
            return (180, 70, 110)
        if y >= 150:
            return (126, 164, 92) if changed and y < 160 else (120, 160, 90)
        return (205, 226, 236)

    return at


put(L + "plan.bmp", bmp(320, 220, scene(False)), OLD)
put(R + "plan.bmp", bmp(320, 220, scene(True)), NEW)

# The rest are ordinary files kept in the project. Only their dates need setting.
NEWER = {
    L + "src/notes.txt",
    R + "images/plan.svg",
    R + "src/main.rs",
    R + "stock.csv",
    R + "todo.txt",
    R + "data.bin",
    R + "plan.bmp",
}
for side in (L, R):
    for folder, _, names in os.walk(side):
        for name in names:
            path = os.path.join(folder, name).replace(os.sep, "/")
            ts = NEW if path in NEWER else OLD
            os.utime(path, (ts, ts))
# One second apart, which the two second allowance still counts as the same.
os.utime(R + "readme.md", (OLD + 1, OLD + 1))
