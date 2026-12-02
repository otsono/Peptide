"""what the harness scripts ask the operating system for, answered the same way on macOS, Linux
and Windows: which processes are up, ending them, a process's cpu, following a log as it is
written, and where the temp, session and game folders are.

every script under tools/ goes through here instead of calling pkill / pgrep / ps / tail itself.
"""
import glob, os, queue, re, subprocess, sys, tempfile, threading, time

WINDOWS = os.name == "nt"

# the Fraymakers engine's process name: Steam ships the runtime under the game's name on Windows
ENGINE = os.path.splitext(os.environ.get("FRAY_ENGINE", ""))[0] or ("Fraymakers" if WINDOWS else "hl")
SSF2 = "SSF2-patched"


def exe(path):
    """the path of a binary we built, as this platform names it."""
    return path + ".exe" if WINDOWS and not path.lower().endswith(".exe") else path


def tmp(name):
    """a file in the platform's temp folder (the one the peptide binary uses too)."""
    return os.path.join(tempfile.gettempdir(), name)


def session_dir():
    """where a session started with no --dir keeps its files: the binary's own rule."""
    d = os.environ.get("PEPTIDE_SESSION_DIR", "").strip()
    if d:
        return d
    return os.path.join(os.environ.get("HOME") or tempfile.gettempdir(), ".peptide", "session")


# ── processes ─────────────────────────────────────────────────────────────────────────────

def _table():
    """every process as (pid, name, command line)."""
    rows = []
    if WINDOWS:
        ps = ("Get-CimInstance Win32_Process | ForEach-Object "
              "{ '{0}|{1}|{2}' -f $_.ProcessId, $_.Name, $_.CommandLine }")
        out = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", ps],
                             capture_output=True, text=True, errors="replace").stdout
        for line in out.splitlines():
            f = line.split("|", 2)
            if len(f) == 3 and f[0].strip().isdigit():
                rows.append((int(f[0]), os.path.splitext(f[1].strip())[0], f[2].strip() or f[1].strip()))
    else:
        # asked for one at a time: a program's path can hold spaces, so neither splits from the other
        def column(what):
            out = subprocess.run(["ps", "-A", "-o", f"pid=,{what}="], capture_output=True,
                                 text=True, errors="replace").stdout
            got = {}
            for line in out.splitlines():
                f = line.split(None, 1)
                if len(f) == 2 and f[0].isdigit():
                    got[int(f[0])] = f[1].strip()
            return got
        names, args = column("comm"), column("args")
        for pid, name in names.items():
            rows.append((pid, os.path.basename(name), args.get(pid, name)))
    return rows


def pids(name=None, cmdline=None):
    """the processes called exactly `name` (no folder, no .exe), or whose command line holds
    the text `cmdline`. this process is never one of them."""
    me, want = os.getpid(), (name or "").lower()
    found = []
    for pid, pname, args in _table():
        if pid == me:
            continue
        if name is not None and pname.lower() == want:
            found.append(pid)
        elif cmdline is not None and cmdline.lower() in args.replace('"', "").replace(".exe", "").lower():
            found.append(pid)
    return found


def running(name=None, cmdline=None):
    return bool(pids(name, cmdline))


def end(name=None, cmdline=None, hard=False):
    """end every matching process. `hard` does not ask first (Windows never can)."""
    for pid in pids(name, cmdline):
        if WINDOWS:
            subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
        else:
            subprocess.run(["kill", "-9" if hard else "-TERM", str(pid)], capture_output=True)


def end_and_wait(name=None, cmdline=None, hard=False, tries=100):
    """end every matching process and return once none is left. the system gives no event for
    a stranger's process ending, so this is a short poll."""
    end(name, cmdline, hard)
    for _ in range(tries):
        if not running(name, cmdline):
            return True
        time.sleep(0.05)
    return False


def _win_handle(pid):
    import ctypes
    k = ctypes.windll.kernel32
    k.OpenProcess.restype = ctypes.c_void_p
    # SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
    return k, k.OpenProcess(0x00100000 | 0x1000, False, int(pid))


def alive(pid):
    """whether process `pid` is up. asks without touching it: on Windows a signal of 0 is not
    a question, it ends the process."""
    try:
        pid = int(pid)
    except (TypeError, ValueError):
        return False
    if pid <= 0:
        return False
    if WINDOWS:
        import ctypes
        k, h = _win_handle(pid)
        if not h:
            return False
        try:
            return k.WaitForSingleObject(ctypes.c_void_p(h), 0) == 258  # WAIT_TIMEOUT: not ended
        finally:
            k.CloseHandle(ctypes.c_void_p(h))
    try:
        os.kill(pid, 0)
        return True
    except PermissionError:
        return True
    except (ProcessLookupError, OSError):
        return False


def cpu_seconds(pid):
    """cpu time process `pid` has used so far (user + system), or None."""
    if WINDOWS:
        t = _win_times(pid)
        return None if t is None else t[1]
    try:
        r = subprocess.run(["ps", "-p", str(int(pid)), "-o", "utime=,stime="], capture_output=True, text=True)
        total, seen = 0.0, False
        for t in r.stdout.split():
            parts = [float(x) for x in t.replace("-", ":").split(":")]
            total += sum(v * 60 ** i for i, v in enumerate(reversed(parts)))
            seen = True
        return total if seen else None
    except (OSError, ValueError):
        return None


def _win_times(pid):
    """(seconds since it started, cpu seconds used) for a Windows process."""
    import ctypes
    from ctypes import wintypes
    k, h = _win_handle(pid)
    if not h:
        return None
    try:
        made, gone, kern, user = (wintypes.FILETIME() for _ in range(4))
        if not k.GetProcessTimes(ctypes.c_void_p(h), ctypes.byref(made), ctypes.byref(gone),
                                 ctypes.byref(kern), ctypes.byref(user)):
            return None
        ticks = lambda ft: (ft.dwHighDateTime << 32) | ft.dwLowDateTime  # 100ns each
        started = ticks(made) / 1e7 - 11644473600  # 1601 to 1970
        return time.time() - started, (ticks(kern) + ticks(user)) / 1e7
    finally:
        k.CloseHandle(ctypes.c_void_p(h))


_cpu_last = {}


def cpu_percent(name):
    """how much of one core the process called `name` is using, or None when it is not up.
    Windows keeps no running figure, so there it is the cpu used since this was last asked
    (since the process started, the first time) over the time that took."""
    if not WINDOWS:
        r = subprocess.run(["ps", "-A", "-o", "%cpu=,comm="], capture_output=True, text=True)
        for line in r.stdout.splitlines():
            parts = line.split(None, 1)
            if len(parts) == 2 and os.path.basename(parts[1].strip()) == name:
                try:
                    return float(parts[0])
                except ValueError:
                    pass
        return None
    for pid in pids(name):
        t = _win_times(pid)
        if t is None:
            continue
        age, used = t
        was = _cpu_last.get(pid)
        _cpu_last[pid] = (age, used)
        span, spent = (age, used) if was is None else (age - was[0], used - was[1])
        return 100.0 * spent / span if span > 0 else 0.0
    return None


# ── following a log ───────────────────────────────────────────────────────────────────────

class Follow:
    """every line appended to `path` from now on, put on `q` as it is written. survives the
    file being emptied or replaced. `terminate()` stops it."""

    def __init__(self, path, q):
        self.path, self.q, self.proc, self.stop = path, q, None, False
        if WINDOWS:
            threading.Thread(target=self._poll, daemon=True).start()
        else:
            self.proc = subprocess.Popen(["tail", "-n", "0", "-F", path], stdout=subprocess.PIPE,
                                         stderr=subprocess.DEVNULL, text=True)
            threading.Thread(target=self._pump, daemon=True).start()

    def _pump(self):
        for line in self.proc.stdout:
            self.q.put(line.rstrip("\n"))

    def _poll(self):
        # no tail here, and nothing to wake on when another process appends to a file. the file
        # is opened only to read what is new and closed again, so the folder can be cleared
        def size():
            try:
                return os.path.getsize(self.path)
            except OSError:
                return 0
        at, part = size(), b""
        while not self.stop:
            n = size()
            if n < at:  # emptied or replaced: read it from the top
                at, part = 0, b""
            if n > at:
                try:
                    with open(self.path, "rb") as f:
                        f.seek(at)
                        got = f.read(n - at)
                except OSError:
                    got = b""
                at += len(got)
                *lines, part = (part + got).split(b"\n")
                for line in lines:
                    self.q.put(line.decode("utf8", "replace").rstrip("\r"))
            else:
                time.sleep(0.005)

    def terminate(self):
        self.stop = True
        if self.proc is not None:
            self.proc.terminate()


# ── where the games are ───────────────────────────────────────────────────────────────────

def _steam_libraries():
    if WINDOWS:
        roots = [os.path.join(os.environ.get(v, ""), "Steam") for v in ("ProgramFiles(x86)", "ProgramFiles")
                 if os.environ.get(v)]
    else:
        roots = [os.path.expanduser(p) for p in ("~/Library/Application Support/Steam", "~/.steam/steam",
                                                 "~/.local/share/Steam")]
    libs = []
    for root in roots:
        libs.append(root)
        try:
            vdf = open(os.path.join(root, "steamapps", "libraryfolders.vdf"), encoding="utf8", errors="replace").read()
        except OSError:
            continue
        # a game on another drive is in one of the libraries Steam lists here
        libs += [p.replace("\\\\", "\\") for p in re.findall(r'"path"\s+"([^"]+)"', vdf)]
    return libs


def steam_root():
    """the Steam folder that is there, or None."""
    return next((l for l in _steam_libraries() if os.path.isdir(l)), None)


def fraymakers_root():
    """the Fraymakers install: $FRAYMAKERS_DIR, else wherever Steam keeps it."""
    for c in [os.environ.get("FRAYMAKERS_DIR", "")] + [os.path.join(l, "steamapps", "common", "Fraymakers")
                                                        for l in _steam_libraries()]:
        if c and os.path.isdir(c):
            return c
    return None


def ssf2_data():
    """the installed SSF2's data folder: $SSF2_DATA_DIR, else where its installer puts it."""
    found = [os.environ.get("SSF2_DATA_DIR", ""), "/Applications/SSF2.app/Contents/Resources/data"]
    if WINDOWS:
        for v in ("ProgramFiles(x86)", "ProgramFiles"):
            base = os.environ.get(v)
            if base:
                found += sorted(glob.glob(os.path.join(base, "Super Smash Flash 2*", "data")), reverse=True)
                found.append(os.path.join(base, "SSF2", "data"))
    return next((d for d in found if d and os.path.isdir(d)), None)


if __name__ == "__main__":
    # the shell scripts' way in: `procs.py end|running [--name N] [--cmdline TEXT] [--hard]`,
    # `procs.py fraymakers-root`, `procs.py engine`
    a = sys.argv[1:]
    opt = lambda flag: a[a.index(flag) + 1] if flag in a and a.index(flag) + 1 < len(a) else None
    verb = a[0] if a else ""
    if verb == "end":
        end_and_wait(opt("--name"), opt("--cmdline"), "--hard" in a)
    elif verb == "running":
        sys.exit(0 if running(opt("--name"), opt("--cmdline")) else 1)
    elif verb == "fraymakers-root":
        print(fraymakers_root() or "")
    elif verb == "engine":
        print(ENGINE + (".exe" if WINDOWS else ""))
    else:
        sys.exit(__doc__)
