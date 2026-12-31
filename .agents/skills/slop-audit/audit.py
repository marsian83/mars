#!/usr/bin/env python3
"""The mechanical half of a slop audit over paths or the whole repo. SKILL.md says when to run it.

usage: audit.py plan DIR [--rev REV] [--runs N] [PATH...]
       audit.py coverage DIR TRANSCRIPT_DIR...
       audit.py merge DIR RESULT...
"""
import argparse
import json
import re
import subprocess
import sys
import tarfile
from collections import Counter, defaultdict
from pathlib import Path

SKILL = Path(__file__).resolve().parent
READER_TOKENS = 88_000
PART_BYTES = 52_000
DUP_CLUSTERS = 40
DATA = {"lock": "lock files", "jsonl": "recorded cases", "tsv": "data tables", "svg": "drawings",
        "md": "documents", "ics": "test data", "config": "kernel configs"}
CODE_IN_FIXTURES = {"rs", "py", "sh", "c", "cpp", "qml", "lua", "js", ""}
KEYWORDS = set("""fn let mut pub if else match for while loop return use mod struct enum impl trait self Self
    async await move ref true false None Some Ok Err property signal function var const import def class
    not and or is int bool void auto static Item id""".split())
RISK = {"low": 0, "medium": 1, "high": 2}


def git(*args, **options):
    return subprocess.run(["git", "-C", str(SKILL), *args], check=True, capture_output=True, **options).stdout


def suffix(path):
    name = path.rsplit("/", 1)[-1]
    return name.rsplit(".", 1)[-1] if "." in name else ""


def skipped_as(path, content, lines):
    kind, name = suffix(path), path.rsplit("/", 1)[-1]
    if b"\0" in content[:8000]:
        return "binary files"
    if not content:
        return "empty files"
    if kind in DATA:
        return DATA[kind]
    if name.startswith("LICENSE") or name.endswith("OFL.txt"):
        return "licences"
    if "/goldens/" in path:
        return "recorded cases"
    if "/fixtures/" in path and kind not in CODE_IN_FIXTURES:
        return "test data"
    if kind == "xml" and b"<protocol name=" in content[:4000]:
        return "protocol files"
    if kind == "json" and (len(content) > 20_000 or len(content) / lines > 400):
        return "generated JSON"
    return None


def survey(snap):
    """Every file of the snapshot as path -> (lines, bytes, why it is not read, or None)."""
    found = {}
    for path in sorted(snap.rglob("*")):
        if path.is_symlink() or not path.is_file():
            continue
        content = path.read_bytes()
        lines = content.count(b"\n") + bool(content and not content.endswith(b"\n"))
        name = str(path.relative_to(snap))
        found[name] = (lines, len(content), skipped_as(name, content, max(1, lines)))
    return found


def tokens(lines, size):
    return size / 3.2 + lines * 2.2 + 90


def area(path):
    parts = path.split("/")
    return "/".join(parts[:3] if parts[0] == "src" else parts[:1])


def shares(files):
    """Split the files into one share per reader, breaking between areas where that costs little."""
    share, used = [], 0
    for path, (lines, size, _) in files:
        cost = tokens(lines, size)
        full = used + cost > READER_TOKENS
        if share and (full or used > READER_TOKENS * 0.72 and area(path) != area(share[-1][0])):
            yield share
            share, used = [], 0
        share.append((path, lines, size))
        used += cost
    if share:
        yield share


def reading_line(path, lines, size):
    parts = max(1, -(-size // PART_BYTES))
    if parts == 1:
        return f"{path}\t{lines} lines"
    step = -(-lines // parts)
    ranges = ", ".join(f"offset {1 + i * step} limit {step}" for i in range(parts))
    return f"{path}\t{lines} lines, read in parts: {ranges}"


def plain(line):
    return line.strip()


def without_names(line):
    line = re.sub(r'"(?:\\.|[^"\\])*"', '"S"', line.strip())
    line = re.sub(r"\b\d[\w.]*\b", "0", line)
    return re.sub(r"[A-Za-z_]\w*", lambda m: m[0] if m[0] in KEYWORDS else "x", line)


def repeated(texts, reduce, window, shortest):
    """Pairs of blocks whose reduced lines match, as (file, start, end, file, start, end)."""
    kept, seen = {}, defaultdict(list)
    for path, text in texts.items():
        rows = [(n, reduce(line)) for n, line in enumerate(text.split("\n"), 1)
                if len(re.sub(r"\W", "", line)) >= 3 and not re.match(r"\s*(pub )?(use |mod |import |#include)", line)]
        kept[path] = [n for n, _ in rows]
        for i in range(len(rows) - window + 1):
            seen[hash(tuple(line for _, line in rows[i:i + window]))].append((path, i))
    runs = defaultdict(set)
    for spots in seen.values():
        if 2 <= len(spots) <= 40:
            for a, (one, i) in enumerate(spots):
                for other, j in spots[a + 1:]:
                    if one != other or abs(i - j) >= window:
                        runs[one, other, j - i].add(i)
    for (one, other, shift), starts in runs.items():
        starts = sorted(starts)
        first = last = starts[0]
        for start in [*starts[1:], None]:
            if start == last + 1:
                last = start
                continue
            end = last + window - 1
            if end - first + 1 >= shortest:
                yield (one, kept[one][first], kept[one][end],
                       other, kept[other][first + shift], kept[other][end + shift])
            first = last = start


class Groups:
    def __init__(self):
        self.parent = {}

    def of(self, item):
        while self.parent.setdefault(item, item) != item:
            self.parent[item] = self.parent[self.parent[item]]
            item = self.parent[item]
        return item

    def join(self, one, other):
        self.parent[self.of(one)] = self.of(other)


def copied_blocks(texts):
    """Clusters of near-identical blocks, as (lines beyond the longest copy, [(file, start, end)])."""
    pairs = [*repeated(texts, plain, 6, 7), *repeated(texts, without_names, 9, 14)]
    spans = defaultdict(set)
    for one, a, b, other, c, d in pairs:
        spans[one].add((a, b))
        spans[other].add((c, d))
    block, extent = {}, {}
    for path, ranges in spans.items():
        first = last = None
        for a, b in sorted(ranges):
            if first is None or a > last - 3:
                first, last = a, b
            last = max(last, b)
            block[path, a, b] = (path, first)
            extent[path, first] = last
    groups = Groups()
    for one, a, b, other, c, d in pairs:
        groups.join(block[one, a, b], block[other, c, d])
    clusters = defaultdict(list)
    for (path, first), last in extent.items():
        clusters[groups.of((path, first))].append((path, first, last))
    for places in clusters.values():
        sizes = sorted(last - first + 1 for _, first, last in places)
        if len(places) > 1 and sum(sizes[:-1]) >= 8:
            yield sum(sizes[:-1]), sorted(places)


def within(path, wanted):
    return not wanted or any(path == w or path.startswith(w + "/") for w in wanted)


def plan(args):
    out = args.dir.resolve()
    if out.exists() and any(out.iterdir()):
        sys.exit(f"{out} is not empty: give a new folder")
    snap = out / "snap"
    snap.mkdir(parents=True)
    root = Path(git("rev-parse", "--show-toplevel", text=True).strip())
    rev = git("rev-parse", "--verify", f"{args.rev}^{{commit}}", text=True).strip()
    archive = subprocess.Popen(["git", "-C", str(root), "archive", rev], stdout=subprocess.PIPE)
    with tarfile.open(fileobj=archive.stdout, mode="r|") as tar:
        tar.extractall(snap, filter="data")
    if archive.wait():
        sys.exit("git archive failed")

    wanted = [path.strip("/").removeprefix("./") for path in args.paths]
    missing = [path for path in wanted if not (snap / path).exists()]
    if missing:
        sys.exit(f"not in {rev[:9]}: {', '.join(missing)}")
    files = survey(snap)
    source = {path: about for path, about in files.items() if about[2] is None}
    mine = [(path, about) for path, about in source.items() if within(path, wanted)]
    if not mine:
        sys.exit("no source files there")

    (out / "shares").mkdir()
    (out / "leads").mkdir()
    jobs = []
    for number, share in enumerate(shares(mine), 1):
        name = f"c{number:03}"
        (out / "shares" / f"{name}.txt").write_text("".join(reading_line(*file) + "\n" for file in share))
        jobs.append(name)
    texts = {path: (snap / path).read_text(errors="replace") for path in source}
    copies = sorted(((copied, places) for copied, places in copied_blocks(texts)
                     if any(within(path, wanted) for path, _, _ in places)), key=lambda c: c[1])
    leads = []
    for start in range(0, len(copies), DUP_CLUSTERS):
        name = f"dup{start // DUP_CLUSTERS + 1:02}"
        (out / "leads" / f"{name}.txt").write_text("\n".join(
            f"CLUSTER, up to {copied} copied lines\n" + "".join(f"  {p}:{a}-{b}\n" for p, a, b in places)
            for copied, places in copies[start:start + DUP_CLUSTERS]))
        leads.append(name)
    left_out = defaultdict(list)
    for path, (lines, size, why) in files.items():
        if why and within(path, wanted):
            left_out[why].append((path, lines, size))
    data = [(why, file) for why, some in left_out.items() if why not in ("documents", "lock files", "licences")
            for file in some]
    if data:
        (out / "leads" / "data01.txt").write_text(
            "".join(f"{why}\t{path}\t{lines} lines\t{size // 1024} KB\n" for why, (path, lines, size) in data))
        leads.append("data01")

    types = re.findall(r"^## ([\w-]+):", (SKILL / "catalog.md").read_text(), re.M)
    (out / "plan.json").write_text(json.dumps({"rev": rev, "files": files}))
    for run in range(args.runs):
        (out / f"run{run + 1}.json").write_text(json.dumps({
            "dir": str(out), "skill": str(SKILL), "repo": str(root), "types": types,
            "paths": wanted, "shares": jobs[run::args.runs], "leads": leads[run::args.runs]}))
    print(f"{rev[:9]}: {len(mine)} source files, {sum(a[0] for _, a in mine)} lines, {len(jobs)} readers, "
          f"{len(leads)} cross-checkers, {len(copies)} clusters of copies")
    for why, some in sorted(left_out.items()):
        print(f"  not read: {why}, {len(some)} files, {sum(f[2] for f in some) // 1024} KB")
    print("\n".join(str(out / f"run{run + 1}.json") for run in range(args.runs)))


def answers(transcripts):
    for folder in transcripts:
        labels = {}
        for row in (folder / "journal.jsonl").open():
            row = json.loads(row)
            if row.get("type") == "started":
                labels[row["agentId"]] = row.get("label") or ""
            elif row.get("type") == "result" and row.get("agentId") in labels:
                yield labels[row["agentId"]], folder / f"agent-{row['agentId']}.jsonl"


def lines_read(transcript):
    """File -> line numbers that the Read tool really returned to this agent."""
    asked, seen = {}, defaultdict(set)
    for row in transcript.open():
        content = (json.loads(row).get("message") or {}).get("content")
        for part in content if isinstance(content, list) else []:
            if part.get("type") == "tool_use" and part["name"] == "Read":
                asked[part["id"]] = part["input"].get("file_path", "")
            elif part.get("type") == "tool_result" and "/snap/" in asked.get(part.get("tool_use_id"), ""):
                text = part.get("content")
                if not isinstance(text, str):
                    text = "".join(piece.get("text", "") for piece in text or [])
                path = asked[part["tool_use_id"]].split("/snap/", 1)[1]
                if not part.get("is_error"):
                    seen[path].update(int(n) for n in re.findall(r"^\s*(\d+)\t", text, re.M))
    return seen


def coverage(args):
    read = defaultdict(set)
    for label, transcript in answers(args.transcripts):
        if label.startswith("read:"):
            for path, numbers in lines_read(transcript).items():
                read[path] |= numbers
    total = got = 0
    gaps = []
    for share in sorted((args.dir / "shares").iterdir()):
        for row in share.read_text().splitlines():
            path, about = row.split("\t")
            lines = int(about.split()[0])
            seen = sum(1 for number in read[path] if number <= lines)
            total, got = total + lines, got + seen
            if seen < lines:
                gaps.append(f"  {share.stem} {path}: {seen} of {lines}")
    print(f"read {got} of {total} lines", *gaps, sep="\n")
    sys.exit(bool(gaps))


def merge(args):
    files = json.loads((args.dir / "plan.json").read_text())["files"]

    def numbered(places):
        found = set()
        for place in places:
            path = place["file"].split("/snap/")[-1].removeprefix("./")
            if path not in files:
                print(f"  unknown file in a finding: {path}", file=sys.stderr)
                continue
            found |= {(path, n) for n in range(max(1, place["start"]), min(place["end"], files[path][0]) + 1)}
        return found

    items, failed = [], []
    for name in args.results:
        result = json.loads(name.read_text())
        result = result.get("result", result)
        items += result["items"]
        failed += result["failed"]
    slop, bugs, refused, open_ = [], [], [], []
    for item in items:
        last = item["third"] or item["second"]
        if last is None or last["verdict"] == "unsure":
            open_.append(item)
        elif last["verdict"] in ("needed", "not_a_bug"):
            refused.append(item)
        elif item["kind"] == "bug":
            bugs.append(item | {"severity": last["risk"]})
        else:
            lines = numbered(last["places"])
            net = max(0, len(lines) - last["replace_lines"]) if item["removable"] else 0
            slop.append(item | {"lines": lines, "net": net, "risk": last["risk"], "new": last["replace_lines"],
                                "places": last["places"]})
    owner, kept = {}, []
    for item in sorted(slop, key=lambda item: -item["net"]):
        lines = item.pop("lines")
        item["same_as"] = []
        if item["removable"]:
            taken = Counter(owner[line] for line in lines if line in owner)
            if taken.total() > len(lines) / 2:
                kept[taken.most_common(1)[0][0]]["same_as"].append(item["id"])
                continue
            left = lines - owner.keys()
            source = sum(1 for path, _ in left if files[path][2] is None)
            item["net"] = min(source, max(0, len(left) - round(item["new"] * len(left) / max(1, len(lines)))))
            owner.update(dict.fromkeys(left, len(kept)))
        kept.append(item)
    sample = [item for item in items if item.get("sampled")]
    out = {"slop": kept, "bugs": sorted(bugs, key=lambda b: -RISK[b["severity"]]), "refused": refused,
           "open": open_, "failed": failed}
    (args.dir / "merged.json").write_text(json.dumps(out, indent=1))

    print(f"{sum(k['net'] for k in kept)} lines can go in {len(kept)} findings; {len(bugs)} bugs, "
          f"{len(refused)} refused, {len(open_)} not settled, {len(failed)} agents without an answer")
    if sample:
        verdicts = Counter((item["third"] or {"verdict": "no answer"})["verdict"] for item in sample)
        print(f"random sample of small findings: {dict(verdicts)}")
    for title, key in (("type", lambda k: k["type"]), ("risk", lambda k: k["risk"]),
                       ("area", lambda k: area(k["places"][0]["file"].split("/snap/")[-1]) if k["places"] else "?")):
        totals = defaultdict(lambda: [0, 0])
        for item in kept:
            totals[key(item)][0] += item["net"]
            totals[key(item)][1] += 1
        print(f"by {title}")
        for name, (lines, count) in sorted(totals.items(), key=lambda t: -t[1][0]):
            print(f"  {lines:6} lines  {count:4} findings  {name}")


def main():
    parser = argparse.ArgumentParser(usage=__doc__.split("usage: ", 1)[1])
    commands = parser.add_subparsers(required=True)
    planned = commands.add_parser("plan")
    planned.add_argument("dir", type=Path)
    planned.add_argument("--rev", default="HEAD")
    planned.add_argument("--runs", type=int, default=1)
    planned.add_argument("paths", nargs="*")
    planned.set_defaults(run=plan)
    covered = commands.add_parser("coverage")
    covered.add_argument("dir", type=Path)
    covered.add_argument("transcripts", type=Path, nargs="+")
    covered.set_defaults(run=coverage)
    merged = commands.add_parser("merge")
    merged.add_argument("dir", type=Path)
    merged.add_argument("results", type=Path, nargs="+")
    merged.set_defaults(run=merge)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
