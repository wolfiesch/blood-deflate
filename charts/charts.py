#!/usr/bin/env python3
"""Draw the README charts from results of bench/bench.py.

    python3 charts/charts.py VERSION RUN [RUN]

VERSION is the measured release. Each RUN is a folder in bench/results, one per machine.
Writes speed.svg, tradeoff.svg and engines.svg beside this script.
"""
import collections
import json
import math
import re
import statistics
import sys
from html import escape
from pathlib import Path

ENGINES = {"ferroflate": "ferroflate", "sirocco": "sirocco", "zlib-rs": "zlib-rs", "miniz": "miniz_oxide"}
UNPACK, PACK = ["unpack", "unzip", "idat"], ["package", "zip", "png"]
LEVELS = [1, 6, 9]
# Every engine in the benchmark: Rust first, then C.
ALL = ENGINES | {e: e for e in ["deflate-turbo", "zune-inflate", "zenflate", "zflate", "giong-flate", "fdeflate"]}
ALL |= {"zlib-ng": "zlib-ng (C)", "libdeflate": "libdeflate (C)"}

# Each file brings its own background, so it stays readable wherever it is shown.
STYLE = """
text { font: 13px -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; fill: #1f2328 }
.title { font-size: 18px; font-weight: 600 }
.head { font-weight: 600 }
.small { font-size: 12px }
.soft { fill: #59636e }
.card { fill: #ffffff; stroke: #d1d9e0 }
.grid { stroke: #e4e8ec }
.axis { stroke: #818b98 }
.ferroflate { --c: #c4302b }
.sirocco { --c: #57606a }
.zlib-rs { --c: #8c959f }
.miniz { --c: #b9c0c8 }
.bar, .dot { fill: var(--c) }
.path { stroke: var(--c); fill: none; stroke-width: 2 }
text.ferroflate { fill: #c4302b; font-weight: 600 }
@media (prefers-color-scheme: dark) {
  text { fill: #f0f6fc }
  .soft { fill: #9198a1 }
  .card { fill: #0d1117; stroke: #3d444d }
  .grid { stroke: #262c34 }
  .axis { stroke: #656c76 }
  .ferroflate { --c: #ff6a60 }
  .sirocco { --c: #b1bac4 }
  .zlib-rs { --c: #7d8590 }
  .miniz { --c: #545d68 }
  text.ferroflate { fill: #ff6a60 }
}
"""


def load(run, wanted="apps"):
    """The machine, the rounds, and {(engine, scenario, level): {file: (ns, raw, made)}}."""
    times, sizes = collections.defaultdict(list), {}
    for line in (run / "samples.tsv").read_text().splitlines():
        if line.startswith("#"):
            continue
        _, suite, engine, scenario, level, file, raw, made, _, _, ns = line.split("\t")
        if suite == wanted:
            key = engine, scenario, int(level), file
            times[key].append(int(ns))
            sizes[key] = int(raw), int(made)
    cases = collections.defaultdict(dict)
    for (*case, file), ns in times.items():
        cases[tuple(case)][file] = statistics.median(ns), *sizes[*case, file]
    cpu = json.loads((run / "environment.json").read_text())["cpu"]
    return re.sub(r" \d+-Core Processor$", "", cpu), max(map(len, times.values())), cases


def files(cases, engine, level):
    """Every file of the three tasks, for decompression if level is 0."""
    return {(s, f): v for s in (PACK if level else UNPACK) for f, v in cases[engine, s, level].items()}


def speedup(cases, engine, level):
    """How many times as fast as miniz_oxide, as a geometric mean over the files."""
    ours, base = files(cases, engine, level), files(cases, "miniz", level)
    assert ours.keys() == base.keys()
    return statistics.geometric_mean(base[f][0] / ours[f][0] for f in ours)


def text(x, y, content, kind="", anchor="start"):
    return f'<text x="{x:.1f}" y="{y:.1f}" class="{kind}" text-anchor="{anchor}">{escape(content)}</text>'


def line(x1, y1, x2, y2, kind):
    return f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" class="{kind}"/>'


def write(name, height, title, desc, body):
    path = Path(__file__).with_name(f"{name}.svg")
    size = f'viewBox="0 0 840 {height}" width="840" height="{height}"'
    path.write_text("\n".join([
        f'<svg xmlns="http://www.w3.org/2000/svg" {size} role="img" aria-labelledby="{name}-title {name}-desc">',
        f'<title id="{name}-title">{escape(title)}</title>', f'<desc id="{name}-desc">{escape(desc)}</desc>',
        f"<style>{STYLE}</style>", f'<rect x="0.5" y="0.5" width="839" height="{height - 1}" rx="8" class="card"/>',
        *body, "</svg>", ""]))
    print(path)


def speed(runs, note):
    left, gap, width, top = [136, 492], 20, 280, 108
    scale = width / 5
    title = "Speed compared with miniz_oxide"
    body = [text(24, 36, title, "title"),
            text(24, 58, "How many times as fast as flate2's default engine. Longer bars are faster.", "soft")]
    desc = []
    for x, (cpu, _, cases) in zip(left, runs):
        body.append(text(x, 88, cpu, "head"))
        y = top
        for level in [0] + LEVELS:
            task = f"Compress, level {level}" if level else "Decompress"
            if x == left[0]:
                body.append(text(24, y + 12, task, "head"))
            y += 22
            body.append(line(x + scale, y - 3, x + scale, y + 4 * gap - 3, "axis"))
            found = []
            for engine, name in ENGINES.items():
                times = speedup(cases, engine, level)
                found.append(f"{name} {times:.2f}x")
                if x == left[0]:
                    body.append(text(24, y + 11, name, "ferroflate" if engine == "ferroflate" else ""))
                body.append(f'<rect x="{x}" y="{y}" width="{times * scale:.1f}" height="14" rx="2" class="bar {engine}"/>')
                body.append(text(x + times * scale + 6, y + 11, f"{times:.2f}x", "ferroflate" if engine == "ferroflate" else "soft"))
                y += gap
            desc.append(f"{cpu}, {task}: {', '.join(found)}.")
            y += 14
    body.append(text(24, y + 12, note, "soft small"))
    write("speed", y + 30, title, " ".join(desc), body)


def tradeoff(runs, note):
    left, width, top, height = [68, 484], 320, 124, 280
    # Where each name goes from the dot of one level, clear of every line.
    names = {"ferroflate": (6, 12, -4), "sirocco": (1, 2, 20), "zlib-rs": (1, 10, 5), "miniz": (1, 10, 5)}
    title = "Compression: speed against file size"
    body = [text(24, 36, title, "title"),
            text(24, 58, "The dots are levels 9, 6 and 1, from left to right. Right is faster, up is smaller output.", "soft")]
    panels, desc = [], []
    for cpu, _, cases in runs:
        points = {}
        for engine in ENGINES:
            for level in LEVELS:
                done = files(cases, engine, level).values()
                points[engine, level] = (statistics.geometric_mean(raw / ns * 1000 for ns, raw, _ in done),
                                         100 * (1 - sum(made for *_, made in done) / sum(raw for _, raw, _ in done)))
        panels.append((cpu, points))
    rates = [p[0] for _, points in panels for p in points.values()]
    saved = [p[1] for _, points in panels for p in points.values()]
    lo, hi = math.log(min(rates) / 1.3), math.log(max(rates) * 1.3)
    bottom, ceiling = math.floor(min(saved)) - 1, math.ceil(max(saved)) + 1
    for x, (cpu, points) in zip(left, panels):
        def across(rate, x=x):
            return x + (math.log(rate) - lo) / (hi - lo) * width

        def down(part):
            return top + (ceiling - part) / (ceiling - bottom) * height

        body += [text(x, 90, cpu, "head"), text(x, 110, "Space saved", "soft small")]
        for part in range(bottom + bottom % 2, ceiling + 1, 2):
            body += [line(x, down(part), x + width, down(part), "grid"), text(x - 8, down(part) + 4, f"{part}%", "soft small", "end")]
        for rate in [10, 20, 50, 100, 200, 500, 1000]:
            if lo < math.log(rate) < hi:
                body += [line(across(rate), top, across(rate), top + height, "grid"),
                         text(across(rate), top + height + 18, str(rate), "soft small", "middle")]
        body += [line(x, top + height, x + width, top + height, "axis"),
                 text(x + width / 2, top + height + 38, "MB/s of input (log scale)", "soft small", "middle")]
        for engine, name in reversed(ENGINES.items()):
            at = [(across(points[engine, l][0]), down(points[engine, l][1])) for l in LEVELS]
            body.append(f'<polyline points="{" ".join(f"{a:.1f},{b:.1f}" for a, b in at)}" class="path {engine}"/>')
            body += [f'<circle cx="{a:.1f}" cy="{b:.1f}" r="4.5" class="dot {engine}"/>' for a, b in at]
            level, dx, dy = names[engine]
            a, b = at[LEVELS.index(level)]
            body.append(text(a + dx, b + dy, name, "ferroflate" if engine == "ferroflate" else "small"))
            desc.append(f"{cpu}, {name}: " + ", ".join(
                f"level {l} {points[engine, l][0]:.0f} MB/s and {points[engine, l][1]:.1f}% saved" for l in LEVELS) + ".")
    y = top + height + 70
    body.append(text(24, y, note, "soft small"))
    write("tradeoff", y + 18, title, " ".join(desc), body)


def engines(folders, version):
    runs = [load(run, "engines") for run in folders]
    rust = {json.loads((run / "environment.json").read_text())["rustc"].split()[1] for run in folders}
    left, gap, width, top = [136, 492], 18, 220, 146
    tasks = [("Decompress", "decode", 0, "")] + [(f"Compress, level {l}", "encode", l, "") for l in LEVELS]
    tasks.append(("Decompress 4 KiB pieces", "decode-pieces", 0, "@4096"))

    def compare(cases, engine, scenario, level, end):
        """Speed against miniz_oxide, and for compression how much larger the output is. None without this level."""
        ours, base = ({f: v for f, v in cases[e, scenario, level].items() if f.endswith(end)} for e in (engine, "miniz"))
        if engine == "fdeflate" and level in (6, 9):
            return None
        if len(base) != 12 or ours.keys() != base.keys():
            raise ValueError(f"incomplete Silesia results for {engine} {scenario} {level} {end}")
        return (statistics.geometric_mean(base[f][0] / ours[f][0] for f in ours),
                level and sum(v[2] for v in ours.values()) / sum(v[2] for v in base.values()) - 1)

    found = [[[compare(cases, engine, *task[1:]) for engine in ALL] for task in tasks]
             for *_, cases in runs]
    scale = width / max(result[0] for panel in found for group in panel for result in group if result)
    title = "Twelve DEFLATE engines on the Silesia files"
    body = [text(24, 36, title, "title"),
            text(24, 58, "How many times as fast as miniz_oxide, flate2's default engine. Longer bars are faster.", "soft"),
            text(24, 76, "For compression, the percentage compares the output size with miniz_oxide's. Below zero is smaller.", "soft"),
            text(24, 94, "The same level can mean a different amount of work in each engine.", "soft")]
    desc = []
    for x, (cpu, *_), panel in zip(left, runs, found):
        body.append(text(x, 126, cpu, "head"))
        y = top
        for (task, _, level, _), group in zip(tasks, panel):
            if x == left[0]:
                body.append(text(24, y + 12, task, "head"))
            y += 22
            body.append(line(x + scale, y - 3, x + scale, y + len(group) * gap - 3, "axis"))
            said = []
            for (engine, name), result in zip(ALL.items(), group):
                kind = "ferroflate" if engine == "ferroflate" else ""
                if x == left[0]:
                    body.append(text(24, y + 11, name, kind))
                if result:
                    times, grew = result
                    label, end = f"{times:.2f}x" + (f", {grew:+.1%}" if level else ""), x + times * scale
                    body.append(f'<rect x="{x}" y="{y}" width="{times * scale:.1f}" height="13" rx="2" class="bar {kind or "zlib-rs"}"/>')
                else:
                    label, end = f"no level {level}", x + scale
                said.append(f"{name} {label}")
                body.append(text(end + 6, y + 11, label, kind or "soft"))
                y += gap
            desc.append(f"{cpu}, {task}: {'; '.join(said)}.")
            y += 14
    rounds = " and ".join(f"{n} rounds on the {cpu}" for cpu, n, _ in runs)
    body += [text(24, y + 12, "Through flate2: ferroflate, sirocco, zlib-rs, miniz_oxide and zlib-ng. The other seven are called directly.", "soft small"),
             text(24, y + 30, f"fdeflate has a single compression level, shown as level 1. ferroflate {version}, Rust {', '.join(sorted(rust))}, 1 thread.", "soft small"),
             text(24, y + 48, f"Geometric mean over 12 files, {rounds}.", "soft small")]
    write("engines", y + 66, title, " ".join(desc), body)


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    runs = [load(Path(run)) for run in sys.argv[2:]]
    count = {len(files(cases, "ferroflate", level)) for *_, cases in runs for level in [0] + LEVELS}
    assert len(count) == 1, "the runs cover different files"
    rounds = " and ".join(str(rounds) for _, rounds, _ in runs)
    note = (f"ferroflate {sys.argv[1]} through flate2, {count.pop()} real files (packages, ZIP files and PNG images), "
            f"1 thread, {rounds} rounds.")
    speed(runs, note)
    tradeoff(runs, note)
    engines([Path(run) for run in sys.argv[2:]], sys.argv[1])


main()
