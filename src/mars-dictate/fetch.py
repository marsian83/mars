"""Download the models into MODELS (install.sh runs this). Standard library only.

Each model is pinned to a revision. A file is fetched only when it's missing or has the
wrong size, and resumes where a cut-off download stopped, so running this again is cheap.
The bytes done of all that's missing go to PROGRESS (install.sh's install.json, which the
Dictation window shows), at most a few times a second. Models named after PROGRESS are left
out: the cleanup model where a kept measurement says it's too slow (mars_dictate/device.py).
A model not there yet is fetched into NAME.part and renamed once whole, so a folder named
after a model always holds all of it: install.sh and the daemon go by that.
"""
import json
import os
import shutil
import sys
import time
import urllib.request
from pathlib import Path

MODELS = {
    # Parakeet TDT 0.6B v3 as ONNX. The fp32 encoder is converted to 8-bit weights by
    # install.sh (mars_dictate/quantize.py) and then deleted.
    "parakeet-tdt-0.6b-v3": ("istupakov/parakeet-tdt-0.6b-v3-onnx", "8f23f0c03c8761650bdb5b40aaf3e40d2c15f1ce",
                             ["config.json", "vocab.txt", "nemo128.onnx", "decoder_joint-model.int8.onnx",
                              "encoder-model.onnx", "encoder-model.onnx.data"]),
    # Qwen3.5-4B, int4, already converted for OpenVINO. The text parts only (cleanup.py
    # runs it text-only): not the vision models or the multi-token predictor, ~400 MB.
    "qwen3.5-4b-int4": ("OpenVINO/Qwen3.5-4B-int4-ov", "f2377291372c62c0114ee20a094261fa3b193b0b", None),
}
SKIP = ("openvino_vision_", "openvino_mtp_")
# Already converted, so the fp32 encoder isn't needed again
DONE_WITHOUT = {"encoder-model.onnx", "encoder-model.onnx.data"}
CHUNK = 1 << 20
# exit codes besides 0 (something was downloaded) and 1 (failed)
NO_ROOM = 3  # what's missing doesn't fit
NOTHING = 4  # nothing was missing
TOLD_EVERY = 0.25  # seconds between two progress writes


def listing(repo, rev):
    with urllib.request.urlopen(f"https://huggingface.co/api/models/{repo}/tree/{rev}") as r:
        return {f["path"]: f["size"] for f in json.load(r) if f["type"] == "file"}


class Progress:
    """Bytes done of the whole download, written whole to a file at most every TOLD_EVERY."""

    def __init__(self, file, total):
        self.file = Path(file)
        self.total = total
        self.done = 0
        self.told = 0.0

    def add(self, count):
        self.done += count
        now = time.monotonic()
        if now - self.told >= TOLD_EVERY or self.done >= self.total:
            self.told = now
            self.write()

    def write(self):
        new = self.file.with_name(self.file.name + ".new")
        new.write_text(json.dumps({"phase": "download", "done": self.done, "total": self.total}))
        os.replace(new, self.file)


def fetch(url, dest, size, progress):
    part = dest.with_name(dest.name + ".part")
    have = part.stat().st_size if part.exists() else 0
    if have and have == size:  # cut off just before the rename: a server refuses a range past the end
        part.rename(dest)
        return
    req = urllib.request.Request(url, headers={"Range": f"bytes={have}-"} if have < size else {})
    with urllib.request.urlopen(req) as r:
        resumed = have and r.status == 206
        if not resumed:
            progress.add(-have)  # the server sends it all again
        with open(part, "ab" if resumed else "wb") as f:
            while chunk := r.read(CHUNK):
                f.write(chunk)
                progress.add(len(chunk))
    if part.stat().st_size != size:
        raise SystemExit(f"{dest.name}: got {part.stat().st_size} bytes, expected {size}")
    part.rename(dest)


def missing(root, without):
    """(url, dest, size) of each file still to fetch, every listing asked first so the whole
    download's size is known before the first byte, and the (NAME.part, NAME) folders to
    rename after; none of the models named in without"""
    wanted, new = [], []
    for name, (repo, rev, files) in MODELS.items():
        if name in without:
            continue
        target = root / name
        if not target.is_dir():
            new.append((root / f"{name}.part", target))
            target = new[-1][0]
        converted = (target / "encoder-int8.xml").exists() or (target / "encoder-fp16.xml").exists()
        sizes = listing(repo, rev)
        for path in files or [p for p in sizes if p not in (".gitattributes", "README.md") and not p.startswith(SKIP)]:
            if converted and path in DONE_WITHOUT:
                continue
            dest = target / path
            if dest.exists() and dest.stat().st_size == sizes[path]:
                continue
            wanted.append((f"https://huggingface.co/{repo}/resolve/{rev}/{path}", dest, sizes[path]))
    return wanted, new


def main(root, progress_file, without=()):
    root = Path(root)
    wanted, new = missing(root, without)
    progress = Progress(progress_file, sum(size for _, _, size in wanted))
    for _, dest, _ in wanted:
        part = dest.with_name(dest.name + ".part")
        progress.done += part.stat().st_size if part.exists() else 0
    if shutil.disk_usage(root).free < progress.total - progress.done + (500 << 20):
        print(f"not enough room: {(progress.total - progress.done) / 1e9:.1f} GB to download", file=sys.stderr)
        sys.exit(NO_ROOM)
    progress.write()
    for url, dest, size in wanted:
        print(f"downloading {dest.relative_to(root)} ({size / 1e6:.0f} MB)", flush=True)
        dest.parent.mkdir(parents=True, exist_ok=True)
        fetch(url, dest, size, progress)
    for part, target in new:
        part.mkdir(parents=True, exist_ok=True)  # one whose files were all there already
        part.rename(target)
    progress.write()
    if not wanted:
        sys.exit(NOTHING)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
