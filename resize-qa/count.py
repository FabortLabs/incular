"""Counts wrong frames in a film made by resize.ps1.

A frame is right when the window's outer pixels are red on all four sides and
everything inside is blue. Usage: count.py FILM APP MODE TRIAL
"""
import json
import sys

import numpy as np

W, H, FRAMES = 700, 400, 480
path, app, mode, trial = sys.argv[1:5]
times = np.fromfile(path, np.float64, FRAMES)
film = np.memmap(path, np.uint8, "r", FRAMES * 8, (FRAMES, H, W, 4))
bad, sizes = [], []
for i, a in enumerate(film):
    b_, g_, r_ = a[..., 0], a[..., 1], a[..., 2]
    ys, xs = np.where(~((g_ > 200) & (r_ < 60) & (b_ < 60)))
    if len(ys) == 0:
        bad.append((i, "no window"))
        sizes.append(None)
        continue
    t, b, l, r = ys.min(), ys.max() + 1, xs.min(), xs.max() + 1
    sizes.append((int(r - l), int(b - t)))
    red = ((r_ > 200) & (g_ < 60) & (b_ < 60))[t:b, l:r]
    blue = ((b_ > 200) & (r_ < 60) & (g_ < 60))[t:b, l:r]
    ring = min(red[:4].mean(), red[-4:].mean(), red[:, :4].mean(), red[:, -4:].mean())
    inner = blue[16:-16, 16:-16].mean()
    if ring < 0.95 or inner < 0.98:
        bad.append((i, f"{r - l}x{b - t} ring {ring:.2f} inner {inner:.2f}"))
changes = sum(1 for a, b in zip(sizes, sizes[1:]) if a != b)
gaps = np.diff(times)
kinds = {}
for _, text in bad:
    kinds[text] = kinds.get(text, 0) + 1
result = dict(
    app=app, mode=mode, trial=int(trial), wrong=len(bad), changes=changes,
    distinct=len(set(sizes)), missing=sizes.count(None),
    fps=round(1000 * len(gaps) / float(times[-1] - times[0]), 1),
    late=int((gaps > 25).sum()), longest_gap_ms=round(float(gaps.max()), 1),
    kinds=sorted(kinds.items(), key=lambda k: -k[1])[:4],
)
print("QA_RESULT " + json.dumps(result), flush=True)
# About the film alone, never about how many frames were wrong.
# BitBlt itself waits for the desktop, so every film runs a little slow. One
# with a coarse timer runs at 32 frames a second.
if result["fps"] < 45 or gaps.max() > 100 or changes < 10:
    sys.exit("rejected: the film is too slow or shows no resizing")
