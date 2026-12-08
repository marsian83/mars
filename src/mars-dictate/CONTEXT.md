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

## Typing into apps

- Electron apps (VS Code) give no surrounding text over text-input v1/v3. Accessibility can read
  it but cost VS Code 69 % of a core at rest, so there dictation relies on steering and
  `words add`.
- VS Code drops a line break sent as input-method text, so fields it can't see get Shift+Enter
  (`insert.shift_enter`).

## Changing the cleanup prompt

Every prompt change goes through `tests/cases.txt` (`mars-dictate cases`) first, never straight
into the prompt.
