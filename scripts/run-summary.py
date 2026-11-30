"""One line per run log: frame rate and stutter from world entry on, and where the CPU goes.

    py -3 scripts\\run-summary.py logs\\run-A.log logs\\run-B.log [--reports 22] [--skip 0]

From the first 5-second report with more than 500 draws a frame ("world"), over --reports of them:
fps mean / harmonic / median / lowest; from the 1-second `frame times` lines in the same span: frames
over 50 and 100 ms and the longest; the list translation (VICTORY_THIN) calls and ms a frame; the
submitting thread's ms a frame; the card's ms a frame. Reads a live log too (shared read).
"""
import argparse
import re
import statistics
from datetime import datetime

REPORT = re.compile(r"victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame .*?, (\d+) draws/frame")
FT = re.compile(r"frame times: (\d+) frames, median ([\d.]+) ms, p95 ([\d.]+), p99 ([\d.]+), longest ([\d.]+); (\d+) over 50 ms, (\d+) over 100 ms")
THIN = re.compile(r"\(VICTORY_THIN\): (\d+) in ([\d.]+) ms \(all threads\)")
PREP = re.compile(r"preparing per frame, the submitting thread: ([\d.]+) ms")
CARD = re.compile(r"card meter, read a second after the frames\): ([\d.]+) ms in the title")
STAMP = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)Z")


def when(line):
    m = STAMP.match(line)
    return datetime.fromisoformat(m.group(1)).timestamp() if m else None


def summary(path, reports, skip):
    with open(path, "rb") as f:
        lines = f.read().decode("utf-8", "replace").splitlines()
    rep = []
    for ln in lines:
        m = REPORT.search(ln)
        if m and int(m.group(3)) > 500:
            rep.append((when(ln), float(m.group(1)), int(m.group(3))))
    rep = rep[skip:skip + reports]
    if not rep:
        return "%s: no world reports" % path
    t0, t1 = rep[0][0] - 5.0, rep[-1][0]
    fts, thin, prep, card = [], [], [], []
    for ln in lines:
        if "frame times:" not in ln and "VICTORY_THIN" not in ln and "preparing per frame" not in ln and "card meter" not in ln:
            continue
        t = when(ln)
        if t is None or t < t0 or t > t1:
            continue
        m = FT.search(ln)
        if m:
            fts.append(tuple(float(x) for x in m.groups()))
            continue
        m = THIN.search(ln)
        if m:
            thin.append((int(m.group(1)), float(m.group(2))))
            continue
        m = PREP.search(ln)
        if m:
            prep.append(float(m.group(1)))
            continue
        m = CARD.search(ln)
        if m:
            card.append(float(m.group(1)))
    fps = [r[1] for r in rep]
    frames = sum(f[0] for f in fts)
    o50 = sum(f[5] for f in fts)
    o100 = sum(f[6] for f in fts)
    longest = max((f[4] for f in fts), default=0)
    calls = statistics.mean(c for c, _ in thin) if thin else 0
    tms = statistics.mean(m for _, m in thin) if thin else 0
    return ("%s: %d reps (%.0f s) fps mean %.2f harm %.2f med %.2f min %.2f | frames %d, >50ms %d (%.1f%%), >100ms %d (%.2f%%), longest %.0f"
            " | thin %.0f calls %.1f ms (%.2f us) | submit %.1f ms | card %.1f ms | draws %.0f") % (
        path.split("\\")[-1].split("/")[-1], len(rep), t1 - t0, statistics.mean(fps), statistics.harmonic_mean(fps),
        statistics.median(fps), min(fps), frames, o50, 100.0 * o50 / max(frames, 1), o100, 100.0 * o100 / max(frames, 1),
        longest, calls, tms, 1000.0 * tms / calls if calls else 0, statistics.mean(prep) if prep else 0,
        statistics.mean(card) if card else 0, statistics.mean(r[2] for r in rep))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("logs", nargs="+")
    ap.add_argument("--reports", type=int, default=22)
    ap.add_argument("--skip", type=int, default=0)
    a = ap.parse_args()
    for p in a.logs:
        print(summary(p, a.reports, a.skip))


if __name__ == "__main__":
    main()
