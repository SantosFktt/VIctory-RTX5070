"""Reads a VICTORY_PROFILE file and names its frames with victory.pdb (dbghelp).

    py -3 scripts\\profile-report.py logs\\prof\\p1.txt [--exe target\\release-zen5\\victory.exe]
        [--threads victory-list] [--top 40] [--lines]

The profile (crates/victory-loader/src/profile.rs) has
    thread <id> <start> <cpu ms> <samples> <name>
    stack <thread> <phase> <count> <frame>;<frame>;...   (innermost first, module+0xrva)
Prints, per group of threads (names without their trailing number), where the
samples are: self (innermost frame, inlined functions named), the first frame of
ours under a system call (what waited), and inclusive (each function once a stack).
"""
import argparse
import collections
import ctypes
import ctypes.wintypes as wt
import os
import re
import sys

BASE = 0x140000000


class SYMBOL_INFOW(ctypes.Structure):
    _fields_ = [
        ("SizeOfStruct", wt.ULONG), ("TypeIndex", wt.ULONG), ("Reserved", ctypes.c_uint64 * 2),
        ("Index", wt.ULONG), ("Size", wt.ULONG), ("ModBase", ctypes.c_uint64), ("Flags", wt.ULONG),
        ("Value", ctypes.c_uint64), ("Address", ctypes.c_uint64), ("Register", wt.ULONG),
        ("Scope", wt.ULONG), ("Tag", wt.ULONG), ("NameLen", wt.ULONG), ("MaxNameLen", wt.ULONG),
        ("Name", ctypes.c_wchar * 1024),
    ]


class IMAGEHLP_LINEW64(ctypes.Structure):
    _fields_ = [
        ("SizeOfStruct", wt.DWORD), ("Key", ctypes.c_void_p), ("LineNumber", wt.DWORD),
        ("FileName", ctypes.c_wchar_p), ("Address", ctypes.c_uint64),
    ]


class Symbols:
    def __init__(self, exe):
        self.dbg = ctypes.WinDLL(os.path.join(os.environ["SystemRoot"], "System32", "dbghelp.dll"))
        d = self.dbg
        d.SymSetOptions.argtypes = [wt.DWORD]
        d.SymInitializeW.argtypes = [wt.HANDLE, wt.LPCWSTR, wt.BOOL]
        d.SymLoadModuleExW.restype = ctypes.c_uint64
        d.SymLoadModuleExW.argtypes = [wt.HANDLE, wt.HANDLE, wt.LPCWSTR, wt.LPCWSTR, ctypes.c_uint64,
                                       wt.DWORD, ctypes.c_void_p, wt.DWORD]
        d.SymFromAddrW.argtypes = [wt.HANDLE, ctypes.c_uint64, ctypes.POINTER(ctypes.c_uint64),
                                   ctypes.POINTER(SYMBOL_INFOW)]
        d.SymAddrIncludeInlineTrace.restype = wt.DWORD
        d.SymAddrIncludeInlineTrace.argtypes = [wt.HANDLE, ctypes.c_uint64]
        d.SymQueryInlineTrace.argtypes = [wt.HANDLE, ctypes.c_uint64, wt.DWORD, ctypes.c_uint64,
                                          ctypes.c_uint64, ctypes.POINTER(wt.DWORD), ctypes.POINTER(wt.DWORD)]
        d.SymFromInlineContextW.argtypes = [wt.HANDLE, ctypes.c_uint64, wt.ULONG,
                                            ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(SYMBOL_INFOW)]
        d.SymGetLineFromInlineContextW.argtypes = [wt.HANDLE, ctypes.c_uint64, wt.ULONG, ctypes.c_uint64,
                                                   ctypes.POINTER(wt.DWORD), ctypes.POINTER(IMAGEHLP_LINEW64)]
        self.h = wt.HANDLE(0x5EED)
        d.SymSetOptions(0x2 | 0x10 | 0x200 | 0x80000)
        if not d.SymInitializeW(self.h, os.path.dirname(os.path.abspath(exe)), False):
            sys.exit("SymInitializeW failed")
        if not d.SymLoadModuleExW(self.h, None, os.path.abspath(exe), None, BASE, 0, None, 0):
            sys.exit("SymLoadModuleExW failed for " + exe)
        self.cache = {}
        # System DLLs, named by their exports (the system call stubs a waiting thread sits in).
        self.system = {}
        self.next_base = 0x200000000

    def system_name(self, module, rva, ret):
        """`module!export+off` for a DLL in System32 (exports only), or None."""
        key = module.lower()
        if key not in self.system:
            path = os.path.join(os.environ["SystemRoot"], "System32", module)
            base = 0
            if os.path.exists(path):
                base = self.dbg.SymLoadModuleExW(self.h, None, path, None, self.next_base, 0, None, 0)
                self.next_base += 0x10000000
            self.system[key] = base
        base = self.system[key]
        if not base:
            return None
        s = SYMBOL_INFOW()
        s.SizeOfStruct = 88
        s.MaxNameLen = 1023
        disp = ctypes.c_uint64(0)
        if not self.dbg.SymFromAddrW(self.h, base + rva - (1 if ret else 0), ctypes.byref(disp), ctypes.byref(s)):
            return None
        return "%s!%s" % (module.split(".")[0], s.Name)

    def _name(self, addr, ctx=None):
        s = SYMBOL_INFOW()
        s.SizeOfStruct = 88
        s.MaxNameLen = 1023
        disp = ctypes.c_uint64(0)
        ok = (self.dbg.SymFromInlineContextW(self.h, addr, ctx, ctypes.byref(disp), ctypes.byref(s))
              if ctx is not None else self.dbg.SymFromAddrW(self.h, addr, ctypes.byref(disp), ctypes.byref(s)))
        return s.Name if ok else None

    def _line(self, addr, ctx):
        ln = IMAGEHLP_LINEW64()
        ln.SizeOfStruct = ctypes.sizeof(IMAGEHLP_LINEW64)
        disp = wt.DWORD(0)
        if self.dbg.SymGetLineFromInlineContextW(self.h, addr, ctx, 0, ctypes.byref(disp), ctypes.byref(ln)):
            f = ln.FileName or "?"
            f = re.sub(r"^.*[\\/](crates|apps)[\\/]", "", f)
            return "%s:%d" % (f.replace("\\", "/"), ln.LineNumber)
        return None

    def frames(self, rva, ret):
        """Names at rva, innermost inlined function first, the outer function last."""
        key = (rva, ret)
        if key in self.cache:
            return self.cache[key]
        addr = BASE + rva - (1 if ret else 0)
        out = []
        n = self.dbg.SymAddrIncludeInlineTrace(self.h, addr)
        ctx0 = None
        if n:
            ctx, idx = wt.DWORD(0), wt.DWORD(0)
            if self.dbg.SymQueryInlineTrace(self.h, addr, 0, addr, addr, ctypes.byref(ctx), ctypes.byref(idx)):
                ctx0 = ctx.value
                for i in range(n):
                    nm = self._name(addr, ctx.value + i)
                    if nm:
                        out.append((nm, self._line(addr, ctx.value + i)))
        nm = self._name(addr) or ("victory.exe+%#x" % rva)
        out.append((nm, self._line(addr, (ctx0 + n) if ctx0 is not None else 0)))
        self.cache[key] = out
        return out


def short(name):
    name = re.sub(r"<[^<>]*(<[^<>]*(<[^<>]*>[^<>]*)*>[^<>]*)*>", "<..>", name)
    return name if len(name) < 140 else name[:137] + "..."


def group_of(name):
    return re.sub(r"[-_ ]?\d+$", "", name) or "(no name)"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("profile")
    ap.add_argument("--exe", default=os.path.join("target", "release-zen5", "victory.exe"))
    ap.add_argument("--threads", default="", help="only groups whose name contains this")
    ap.add_argument("--top", type=int, default=40)
    ap.add_argument("--lines", action="store_true", help="name self frames by file:line too")
    a = ap.parse_args()

    threads, stacks, rounds = {}, [], 0
    with open(a.profile, encoding="utf-8", errors="replace") as f:
        for line in f:
            p = line.rstrip("\n").split(" ", 5)
            if p[0] == "rounds":
                rounds = int(p[1])
            elif p[0] == "thread" and len(p) >= 5:
                threads[p[1]] = (p[5] if len(p) > 5 else "", float(p[3]), int(p[4]), p[2])
            elif p[0] == "stack":
                q = line.rstrip("\n").split(" ", 4)
                stacks.append((q[1], int(q[3]), [x for x in q[4].split(";") if x]))
    syms = Symbols(a.exe)

    def named(frames):
        """Each frame -> list of (function, line) innermost first; other modules as is."""
        out = []
        for i, fr in enumerate(frames):
            m = re.match(r"(?i)victory\.exe\+0x([0-9a-f]+)$", fr)
            if m:
                out.append(syms.frames(int(m.group(1), 16), i > 0))
                continue
            m = re.match(r"(?i)((?:ntdll|kernelbase|kernel32|win32u|ucrtbase)\.dll)\+0x([0-9a-f]+)$", fr)
            nm = syms.system_name(m.group(1), int(m.group(2), 16), i > 0) if m else None
            out.append([(nm or fr.split("+")[0], None)])
        return out

    groups = collections.defaultdict(lambda: {"cpu": 0.0, "samples": 0, "n": 0, "self": collections.Counter(),
                                              "wait": collections.Counter(), "incl": collections.Counter(),
                                              "total": 0})
    print("rounds %d" % rounds)
    print("%-34s %9s %8s" % ("thread group", "cpu ms", "threads"))
    for tid, (name, cpu, samples, _start) in threads.items():
        g = groups[group_of(name)]
        g["cpu"] += cpu
        g["samples"] += samples
        g["n"] += 1
    for name, g in sorted(groups.items(), key=lambda kv: -kv[1]["cpu"])[:30]:
        print("%-34s %9.0f %8d" % (name[:34], g["cpu"], g["n"]))

    for tid, count, frames in stacks:
        name = threads.get(tid, ("?",))[0]
        gname = group_of(name)
        if a.threads and a.threads not in gname:
            continue
        g = groups[gname]
        g["total"] += count
        nf = named(frames)
        top = nf[0][0]
        top_key = short(top[0]) + ((" @ " + top[1]) if (a.lines and top[1]) else "")
        g["self"][top_key] += count
        if not re.match(r"(?i)victory\.exe", frames[0]):
            # The system call, the first frame of another system module (Sleep, WaitFor...), and the
            # first frame of ours or of the title's image.
            topname = nf[0][0][0]
            topmod = topname.split("!")[0]
            via = ""
            for fr in nf[1:]:
                n0 = fr[0][0]
                if "::" in n0 or n0.startswith("victory-image") or n0.startswith("victory.exe"):
                    g["wait"][short(topname) + via + " <- " + short(n0)] += count
                    break
                if not via and "!" in n0 and n0.split("!")[0] != topmod:
                    via = " <- " + short(n0)
        seen = set()
        for fr in nf:
            for fn, _ in fr:
                k = short(fn)
                if k not in seen:
                    seen.add(k)
                    g["incl"][k] += count

    for gname, g in sorted(groups.items(), key=lambda kv: -kv[1]["total"]):
        if not g["total"] or (a.threads and a.threads not in gname):
            continue
        t = g["total"]
        print("\n=== %s: %d samples, %d threads, cpu %.0f ms" % (gname, t, g["n"], g["cpu"]))
        print("--- self (innermost, inlined named)")
        for k, v in g["self"].most_common(a.top):
            print("%6.2f%%  %s" % (100.0 * v / t, k))
        print("--- what waited (system call <- first frame of ours)")
        for k, v in g["wait"].most_common(min(a.top, 20)):
            print("%6.2f%%  %s" % (100.0 * v / t, k))
        print("--- inclusive")
        for k, v in g["incl"].most_common(a.top):
            print("%6.2f%%  %s" % (100.0 * v / t, k))


if __name__ == "__main__":
    main()
