"""Who calls a function in a VICTORY_PROFILE file: the chains of our frames above it.

    py -3 scripts\\profile-callers.py logs\\prof\\p2.txt CreateCommittedResource victory-list
        [--exe target\\release-zen5\\victory.exe] [--depth 7] [--top 25]

Matches the function name (a substring) against every frame, ours (victory.pdb, inlined functions
named) and the system DLLs' (by their exports, e.g. `NtGdiDdDDIDestroyAllocation2`), in the stacks
of threads whose name contains the third argument, and counts the chains of our frames from the
first match outwards, as a share of all of those threads' samples.
"""
import argparse
import collections
import importlib.util
import os
import re

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("profile_report", os.path.join(HERE, "profile-report.py"))
pr = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pr)

SYSTEM = re.compile(r"(?i)((?:ntdll|kernelbase|kernel32|win32u|ucrtbase)\.dll)\+0x([0-9a-f]+)$")
OURS = re.compile(r"(?i)victory\.exe\+0x([0-9a-f]+)$")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("profile")
    ap.add_argument("function")
    ap.add_argument("threads")
    ap.add_argument("--exe", default=os.path.join("target", "release-zen5", "victory.exe"))
    ap.add_argument("--depth", type=int, default=7)
    ap.add_argument("--top", type=int, default=25)
    a = ap.parse_args()
    names_of, stacks = {}, []
    with open(a.profile, encoding="utf-8", errors="replace") as f:
        for line in f:
            p = line.rstrip("\n").split(" ", 5)
            if p[0] == "thread":
                names_of[p[1]] = p[5] if len(p) > 5 else ""
            elif p[0] == "stack":
                q = line.rstrip("\n").split(" ", 4)
                stacks.append((q[1], int(q[3]), [x for x in q[4].split(";") if x]))
    syms = pr.Symbols(a.exe)
    chains, total = collections.Counter(), 0
    for tid, n, frames in stacks:
        if a.threads not in names_of.get(tid, ""):
            continue
        total += n
        names = []
        for i, fr in enumerate(frames):
            m = OURS.match(fr)
            if m:
                names.extend(pr.short(fn) for fn, _ in syms.frames(int(m.group(1), 16), i > 0))
                continue
            m = SYSTEM.match(fr)
            nm = syms.system_name(m.group(1), int(m.group(2), 16), i > 0) if m else None
            names.append(nm or fr.split("+")[0])
        hit = next((k for k, nm in enumerate(names) if a.function in nm), None)
        if hit is None:
            continue
        ours = [nm for nm in names[hit:] if "::" in nm and not nm.startswith(("core::", "alloc::", "std::", "windows::"))]
        chains[" <- ".join(ours[: a.depth]) or names[hit]] += n
    s = sum(chains.values())
    print("%s in %s: %d of %d samples (%.2f%%)" % (a.function, a.threads, s, total, 100.0 * s / max(total, 1)))
    for k, v in chains.most_common(a.top):
        print("%6.2f%%  %s" % (100.0 * v / max(total, 1), k))


if __name__ == "__main__":
    main()
