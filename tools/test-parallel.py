#!/usr/bin/env python3
"""every test of the workspace, as `cargo test --workspace` runs them, over several processes at once.

conversions in one process wait for each other (the converter keeps what it is reading in one place), so
one process leaves most of the cores idle. same tests, same programs: each is started a few times at once,
with its share of the tests by name. `cargo test` runs them all too, slower.

    tools/test-parallel.py [processes at once, default two for every three cores]
"""
import json, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

# (what a failed test printed may hold letters a windows console has not)
sys.stdout.reconfigure(errors="replace")
AT_ONCE = int(sys.argv[1]) if len(sys.argv) > 1 else max(2, round((os.cpu_count() or 4) / 1.5))
CARGO = os.environ.get("CARGO", "cargo").split()
FEW = 40  # a program with fewer tests than this is run once


def programs():
    """the built test programs, each with the folder cargo would run it in"""
    out = subprocess.run(CARGO + ["test", "--workspace", "--no-run", "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE)
    if out.returncode: sys.exit(out.returncode)
    for line in out.stdout.decode().splitlines():
        if not line.startswith("{"): continue
        m = json.loads(line)
        if m.get("executable") and m["profile"]["test"]: yield m["executable"], os.path.dirname(m["manifest_path"])


def share(job):
    exe, home, names, threads = job
    env = dict(os.environ, CARGO_MANIFEST_DIR=home)
    r = subprocess.run([exe, "--exact", f"--test-threads={threads}", *names], cwd=home, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    text = r.stdout.decode(errors="replace")
    done = re.search(r"^test result: .*? (\d+) passed; (\d+) failed; (\d+) ignored", text, re.M)
    ran = sum(map(int, done.groups())) if done else 0
    good = r.returncode == 0 and ran == len(names)
    if not good: print(text if done else f"{text}\n{exe}: ended with {r.returncode} before its tests did", flush=True)
    return good, ran


jobs, asked = [], 0
for exe, home in programs():
    said = subprocess.run([exe, "--list", "--format=terse"], cwd=home, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, check=True).stdout.decode()
    names = [l[:-len(": test")] for l in said.splitlines() if l.endswith(": test")]
    asked += len(names)
    parts = AT_ONCE if len(names) >= FEW else 1
    jobs += [(exe, home, names[i::parts], 2 if parts > 1 else AT_ONCE) for i in range(parts) if names[i::parts]]
with ThreadPoolExecutor(AT_ONCE) as pool: results = list(pool.map(share, jobs))
ran = sum(n for _, n in results)
# (the examples in comments)
docs = subprocess.run(CARGO + ["test", "--workspace", "--doc", "--quiet"], stdout=subprocess.PIPE)
if docs.returncode: print(docs.stdout.decode(errors="replace"))
good = docs.returncode == 0 and ran == asked and all(ok for ok, _ in results)
print(f"{ran} of {asked} tests ran: {'every one passed' if good else 'NOT every one passed'}")
sys.exit(not good)
