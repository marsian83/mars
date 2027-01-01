# mars-dictate

Hold-to-talk dictation: speech to text, an optional cleanup pass, typed into the focused field.
How models load and leave memory is in `mars_dictate/daemon.py`'s header; this file holds what
the code can't show.

## Models (measured on this laptop's Arc GPU)

- Speech to text: Parakeet TDT 0.6B v3 (8-bit encoder on the GPU, int8 decoder on the CPU),
  40-90 ms for 4-12 s of speech. Load from the compiled cache ~2.6 s; the first compile ~40 s.
- Cleanup: Qwen3.5-4B int4, first word ~300 ms, done in 0.5-1.3 s. Its fixed prompt part (517
  tokens) is read once and the state after it restored per cleanup (85 MB): first word 406 →
  104 ms, a whole cleanup 1209 → 972 ms (medians, old and new taking turns, under load),
  outputs identical on tests/cases.txt.
- Rejected: the 2B cleanup model (passed 9 of 14 cases) and the NPU (no faster, the same
  ~0.4 J per run).
- The GPU spends ~1 s on each input length it hasn't seen, so features are padded to 2 s steps
  and each step is warmed at load.

## Machines without a GPU OpenVINO can use (device.py)

OpenVINO's GPU plugin needs an Intel GPU with Intel's compute runtime. intel-compute-runtime
covers Gen12 and newer only: Gen8-Gen11 (2014-2020 laptops) need the AUR's -legacy build, which
conflicts with intel-media-driver. AMD and NVIDIA GPUs are never seen. All of these run on the
CPU.

The runtime (with intel-graphics-compiler, a large share of the ISO) isn't part of a Mars
install: only dictation uses it, and dictation is opt-in. On a Gen12-or-newer Intel GPU without
it, the Dictation window says it runs on the processor and offers Install (a Store plan of
`intel-compute-runtime` and `ocl-icd`, the `libOpenCL.so.1` OpenVINO loads, which the runtime
doesn't pull in). mars-core sees them arrive in pacman's database, from there or anywhere,
and runs `mars-dictate-install.service`; install.sh, seeing Intel's OpenCL driver arrive in
`/etc/OpenCL/vendors` (its `intel*` files only, kept in `gpu.stamp` in the data folder, so
another maker's OpenCL driver changes nothing), compiles for the GPU and restarts the daemon.
The cleanup verdict is kept per device, so the GPU is measured afresh and a cleanup model
deleted on the CPU is downloaded again.

Measured on a 2-core i5-7Y54 (4.5 W, the slowest AVX2 chip at hand), 2026-12-09:

- Speech to text: a third of the speech's length (6 s for 18 s), no word wrong on LibriSpeech
  samples, 2.4 GB at peak (vs 1.0-1.3 GB on the GPU). Live, with the words in progress read
  only where that's quick (session.py LIVE_BUDGET_S): 0.74 cores while talking (1.95 reading
  them every pass), done 0.8-3.4 s after key up, mostly waiting for the pass under way.
- Cleanup: 70 s to the first word with the whole prompt, 0.62 s per word written, 5.9 GB at
  peak: the probe puts a correction at ~17 s, so it stays off there and its model is deleted.
- The probe tracks real cleanups, but load moves both: under a build the Arc GPU measured
  ~3 s (140 ms a word written, real cleanups 1.5-1.9 s) where idle it does ~1 s. Hence
  device.py's margins, and "busy" measured as other programs' share of the processor during
  the probe: the load average counted the probe's own 3 GB read and compute.
- Why cleanup is off is left in `cleanup-off` (data folder): the Dictation window's Settings
  shows it with Test Again (`mars-dictate retest`).
- Vulkan (llama.cpp) is the one route to AMD, NVIDIA and old Intel GPUs; not taken yet.

## Silence

What's left at key up is heard only if some of it is louder than the pause threshold: the
recognizer makes up a word ("Yeah.") from a stretch of silence. Seen replaying clips joined by
exact zeros, on the GPU too.

## Install (install.sh)

- This folder (`mars_dictate/`, `install.sh` and what it reads) is installed as
  `$MARS_PREFIX/lib/mars/dictate` (`/usr` from a package; a dev prefix links it to the
  checkout). The `mars-dictate` script runs `install.sh` from there and puts it on `PYTHONPATH`;
  the venv and models stay per user in `~/.local/share/mars-dictate`.
- Opt-in: it runs as `mars-dictate-install.service` (the dictation slice), one of the
  feature's units: enabled and started when dictation is switched on, at each login and by
  setup.sh while it is on, never before. Switching off stops it; the TERM trap marks the run
  failed (no notification), and the next run resumes the download. Under 7 GiB or without AVX2
  it does nothing and writes nothing: mars-core already says dictation isn't supported.
- The first progress line is written as it starts. A venv rebuild removes `ready` first, so a
  run killed part way never leaves `ready` over a broken venv.
- `~/.cache/mars-dictate/install.json` is mars-core's `dictate.setup` (INTERFACE 3.23):
  `{phase, done, total, message}`, written whole and renamed. fetch.py asks every listing
  first so `total` is the whole download, counts `.part` bytes already there as done, and
  writes at most 4 times a second. Failure messages are shown as they are, so they are
  sentences.
- A failure notifies only while `ready` is there (new model pins); otherwise the Dictation
  window shows it.

## Typing into apps

- Electron apps (VS Code) give no surrounding text over text-input v1/v3. Accessibility can read
  it but cost VS Code 69 % of a core at rest, so there dictation relies on steering and
  `words add`.
- VS Code drops a line break sent as input-method text, so fields it can't see get Shift+Enter
  (`insert.shift_enter`).

## Changing the cleanup prompt

Every prompt change goes through `tests/cases.txt` (`mars-dictate cases`) first, never straight
into the prompt.

## Tests

`tests/run` checks the parts that need no model, microphone or desktop, on a made-up home.
