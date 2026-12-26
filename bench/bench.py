#!/usr/bin/env python3
"""Compare DEFLATE engines for Rust on real files, with one command:

    python3 bench.py                 download the files, build and time every engine
    python3 bench.py --rounds 15     more rounds
    python3 bench.py --resume DIR    go on with a run that was stopped

Needs Python 3.9, Rust, git, curl, a C compiler and CMake (for zlib-ng). It has
no other dependencies. Results go to results/<time>-<machine>/ : samples.tsv gets
the rows of each process as it finishes, and summary.md is written at the end.

apps      PNG, ZIP and .crate files through the png, zip and tar crates, each on
          flate2 with one engine
engines   whole buffers and small pieces through flate2's Compress and Decompress.
          Also the engines that flate2 cannot use, called directly

Every process times one engine. The order of the engines rotates each round. On
Linux, BENCH_CPU=N pins the timed processes to that CPU.
"""

import argparse
import collections
import gzip
import hashlib
import io
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import time
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
CORPUS = ROOT / "corpus"
FLATE2_COMMIT = "5ee4f4c533cc22071f7e4284400adf6083c43dd3"  # rust-lang/flate2-rs, with flate2.patch on top
FLATE2 = ["miniz", "zlib-rs", "sirocco", "ferroflate", "zlib-ng"]
DIRECT = ["deflate-turbo", "zune-inflate", "zenflate", "zflate", "giong-flate", "fdeflate", "libdeflate"]
SUITES = {
    "apps": (FLATE2, "engine-compare", "."),
    "engines": (FLATE2 + DIRECT, "engines", "silesia"),
}
NAMES = {
    "miniz": "miniz_oxide", "ferroflate": "ferroflate", "zlib-rs": "zlib-rs", "sirocco": "sirocco",
    "zlib-ng": "zlib-ng (C)", "fdeflate": "fdeflate", "libdeflate": "libdeflate (C)",
    "deflate-turbo": "deflate-turbo", "zune-inflate": "zune-inflate", "zenflate": "zenflate",
    "zflate": "zflate", "giong-flate": "giong-flate",
}
CASES = {
    "unpack": "Unpack .crate files", "stream": "Unpack .crate files, 8 KiB reads", "unzip": "Unzip wheels, Office files",
    "idat": "Decompress PNG data", "package": "Make .crate files", "zip": "Make ZIP files", "png": "Write PNG files",
    "decode": "Decompress Silesia", "encode": "Compress Silesia",
    "decode-pieces": "Decompress small pieces", "encode-pieces": "Compress small pieces",
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def download():
    files = json.loads((ROOT / "files.json").read_text())
    missing = collections.defaultdict(list)
    for f in files:
        path = CORPUS / f["path"]
        if not path.exists() or sha(path.read_bytes()) != f["sha256"]:
            missing[f["url"]].append(f)
    for n, (url, wanted) in enumerate(missing.items(), 1):
        print(f"download {n}/{len(missing)} {url}", flush=True)
        # Not urllib: some Python builds lack the certificate authority of the Silesia site.
        blob = subprocess.check_output(["curl", "-fsSL", "-A", "deflate-engine-bench", url], timeout=300)
        for f in wanted:
            data = blob
            if f.get("unpack") == "gzip":
                data = gzip.decompress(blob)
            elif f.get("unpack") == "zip":
                with zipfile.ZipFile(io.BytesIO(blob)) as archive:
                    data = archive.read(Path(f["path"]).name)
            if sha(data) != f["sha256"]:
                sys.exit(f"{url}: {f['path']} is not the expected file")
            path = CORPUS / f["path"]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    print(f"{len(files)} files ready", flush=True)


def fetch_flate2():
    """flate2 with a ferroflate backend, and without a default engine."""
    clone = ROOT / "flate2"
    if (clone / "src/ffi/ferroflate.rs").exists():
        return
    if not clone.exists():
        subprocess.check_call(["git", "clone", "-q", "https://github.com/rust-lang/flate2-rs", str(clone)])
    subprocess.check_call(["git", "checkout", "-q", FLATE2_COMMIT], cwd=clone)
    subprocess.check_call(["git", "apply", str(ROOT / "flate2.patch")], cwd=clone)


def build(run, suite, engine):
    name = SUITES[suite][1]
    kept = run / "bin" / f"{suite}-{engine}"
    if kept.exists():
        return kept
    text = subprocess.check_output(
        ["cargo", "build", "--locked", "--release", "--features", engine,
         "--target-dir", str(ROOT / "target" / f"{suite}-{engine}"), "--message-format=json-render-diagnostics"],
        cwd=ROOT / suite, text=True, stderr=subprocess.DEVNULL,
    )
    made = [m for m in map(json.loads, text.splitlines()) if m["reason"] == "compiler-artifact"]
    (binary,) = [m["executable"] for m in made if m["target"]["name"] == name]
    kept.parent.mkdir(parents=True, exist_ok=True)
    part = kept.with_suffix(".part")
    part.write_bytes(Path(binary).read_bytes())
    part.chmod(0o755)
    part.rename(kept)
    with (run / "builds.jsonl").open("a") as log:
        packages = sorted({m["package_id"].rsplit("/", 1)[-1] for m in made})
        print(json.dumps({"suite": suite, "engine": engine, "sha256": sha(kept.read_bytes()), "packages": packages}), file=log)
    print("built", suite, engine, flush=True)
    return kept


def verify(folder, suite):
    """Decode what an engine wrote with Python's zlib, a C library."""
    count = 0
    for path in sorted(p for p in folder.rglob("*") if p.is_file()):
        kind = path.relative_to(folder).parts[0]
        data = path.read_bytes()
        if suite == "engines":
            good = zlib.decompress(data) == (CORPUS / "silesia" / path.name).read_bytes()
        elif kind == "zip":
            with zipfile.ZipFile(CORPUS / kind / path.name) as a, zipfile.ZipFile(io.BytesIO(data)) as b:
                want = [i for i in a.infolist() if not i.is_dir() and i.compress_type == zipfile.ZIP_DEFLATED]
                good = [i.filename for i in want] == b.namelist() and all(a.read(x) == b.read(y) for x, y in zip(want, b.infolist()))
        elif kind == "package":
            good = gzip.decompress(data) == (CORPUS / kind / path.name).with_suffix(".tar").read_bytes()
        else:  # png: the same filtered rows as every other engine, checked below by hash
            at, idat = 8, b""
            while at < len(data):
                size = int.from_bytes(data[at:at + 4], "big")
                if data[at + 4:at + 8] == b"IDAT":
                    idat += data[at + 8:at + 8 + size]
                at += size + 12
            rows = sha(zlib.decompress(idat))
            good = PNG_ROWS.setdefault(path.name, rows) == rows
        if not good:
            sys.exit(f"{path}: wrong contents")
        count += 1
    return count


PNG_ROWS = {}


def done_already(samples):
    """Keep only the rows of finished processes. Each ends in a `#` line."""
    if not samples.exists():
        return set()
    kept, part, done = [], [], set()
    for line in samples.read_text().splitlines(keepends=True):
        part.append(line)
        if line.startswith("#") and line.endswith("\n"):
            kept += part
            part = []
            done.add(tuple(line[1:].split()[:3]))
    samples.write_text("".join(kept))
    return done


def wait_for_quiet(limit):
    """Wait up to a minute for other work on this machine to end."""
    until = time.monotonic() + 60
    while os.getloadavg()[0] > limit and time.monotonic() < until:
        time.sleep(5)


def measure(run, rounds, max_load):
    samples = run / "samples.tsv"
    done = done_already(samples)
    plan = []
    binaries = {(s, e): build(run, s, e) for s, (engines, *_) in SUITES.items() for e in engines}
    for i in range(rounds):
        for suite, (engines, *_) in SUITES.items():
            turn = engines[i % len(engines):] + engines[:i % len(engines)]
            plan += [(str(i), suite, e) for e in (turn if i % 2 == 0 else turn[::-1])]
    prefix = []
    if "BENCH_CPU" in os.environ and sys.platform == "linux":
        prefix = ["taskset", "-c", os.environ["BENCH_CPU"]]
    began = time.monotonic()
    for n, step in enumerate(plan, 1):
        if step in done:
            continue
        i, suite, engine = step
        command = prefix + [str(binaries[suite, engine]), str(CORPUS / SUITES[suite][2])]
        out = run / "out" / f"{suite}-{engine}"
        wait_for_quiet(max_load)
        load = os.getloadavg()[0]
        text = subprocess.check_output(command + [str(out)] + (["--write"] if i == "0" else []), text=True, timeout=1800)
        checked = ""
        if i == "0":
            checked = f"checked {verify(out, suite)}"
            subprocess.run(["rm", "-rf", str(out)], check=True)
        with samples.open("a") as log:
            log.write("".join(f"{i}\t{suite}\t{line}\n" for line in text.splitlines()))
            log.write(f"#{i} {suite} {engine} load {load:.2f} {checked}\n")
            log.flush()
            os.fsync(log.fileno())
        print(f"{n}/{len(plan)} round {int(i) + 1} {suite} {engine} {checked} load {load:.1f} {time.monotonic() - began:.0f}s", flush=True)


def geo(values):
    return math.exp(statistics.fmean(map(math.log, values)))


def summarize(run, base="miniz"):
    times, size = collections.defaultdict(list), {}
    for line in (run / "samples.tsv").read_text().splitlines():
        if line.startswith("#"):
            continue
        _, suite, engine, scenario, level, file, raw, made, _, _, ns = line.split("\t")
        group = file.rsplit("@", 1)[1] if "@" in file else ""
        case = (suite, scenario, int(level), int(group or 0))
        times[case, engine, file].append(int(ns))
        size[case, engine, file] = (int(raw), int(made))
    med = {k: statistics.median(v) for k, v in times.items()}
    env = json.loads((run / "environment.json").read_text())
    out = [f"# {env['cpu']}", "", f"{env['rustc']}, {env['system']}, {max(map(len, times.values()))} rounds.", "",
           f"Speed against {NAMES[base]}, as geometric mean over the files / total time. Above 1 is faster.",
           "Then the size of the output against its size.", ""]
    for suite, (engines, *_) in SUITES.items():
        others = [e for e in engines if e != base]
        out += [f"## {suite}", "", "| Task | Level | " + " | ".join([f"{NAMES[base]} MB/s"] + [NAMES[e] for e in others]) + " |",
                "|---|---|" + "---:|" * (len(others) + 1)]
        for case in sorted({c for c, _, _ in med if c[0] == suite}, key=lambda c: (list(CASES).index(c[1]), c[3], c[2])):
            _, scenario, level, piece = case
            files = [f for c, e, f in med if c == case and e == base]
            raw = sum(size[case, base, f][0] for f in files)
            total = sum(med[case, base, f] for f in files)
            cells = [f"{raw / total * 1e3:.0f}"]
            for e in others:
                if (case, e, files[0]) not in med:
                    cells.append("")
                    continue
                cell = f"{geo([med[case, base, f] / med[case, e, f] for f in files]):.2f} / {total / sum(med[case, e, f] for f in files):.2f}"
                if level:
                    grew = sum(size[case, e, f][1] for f in files) / sum(size[case, base, f][1] for f in files) - 1
                    cell += f", {grew:+.1%}"
                cells.append(cell)
            name = CASES[scenario] + (f", {piece} bytes" if piece else "")
            out.append(f"| {name} | {level or ''} | " + " | ".join(cells) + " |")
        out.append("")
    (run / "summary.md").write_text("\n".join(out))
    print("\n".join(out))


def cpu():
    try:
        if sys.platform == "darwin":
            return subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
        return next(l.split(":", 1)[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name"))
    except (OSError, StopIteration):
        return platform.processor() or platform.machine()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--resume", type=Path)
    parser.add_argument("--max-load", type=float, default=math.inf,
                        help="before each process, wait up to a minute for the load average to drop to this")
    args = parser.parse_args()
    download()
    fetch_flate2()
    run = args.resume or ROOT / "results" / f"{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{platform.machine()}"
    run.mkdir(parents=True, exist_ok=True)
    print(run, flush=True)
    if not (run / "environment.json").exists():
        sources = sorted(p for d in ("bench/apps", "bench/engines", "bench/flate2", "src")
                         for p in (ROOT.parent / d).rglob("*")
                         if p.is_file() and not {"target", ".git"} & set(p.parts))
        (run / "environment.json").write_text(json.dumps({
            "cpu": cpu(), "system": platform.platform(), "cpu_pin": os.environ.get("BENCH_CPU"),
            "rustc": subprocess.check_output(["rustc", "--version"], text=True, cwd=ROOT / "engines").strip(),
            "sources": {str(p.relative_to(ROOT.parent)): sha(p.read_bytes()) for p in sources},
        }, indent=1))
    measure(run, args.rounds, args.max_load)
    summarize(run)


main()
