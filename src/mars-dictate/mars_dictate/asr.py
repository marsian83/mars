"""Speech to text: Parakeet TDT 0.6B v3.

Three parts: the mel features (nemo128.onnx, onnxruntime, CPU), the encoder (8-bit weights
from quantize.py, OpenVINO, the GPU or the CPU: device.py) and the token-by-token decoder
(int8, onnxruntime, CPU). 40–90 ms for 4–12 s of speech on an Arc GPU; a third of the
speech's length on a 2-core CPU.

The decoder is steered toward the user's own words (words.steering(): "Judy", "Hyprland"):
see Steer. It hears them right in the first place, a mishearing it never made before too.
"""
import re
import threading
import time

import numpy as np
import onnxruntime as rt

from .paths import PARAKEET

RATE = 16000
STEP = 200  # feature frames (10 ms each): inputs are padded to 2 s steps
WARM_UPTO = 2400  # 24 s: a live window never gets longer (session.py cuts at 18 s)
FRAME_S = 0.08  # one encoder frame: 8 feature frames
FRAME_SAMPLES = int(FRAME_S * RATE)
# Log-probability added to a piece that starts one of the user's words, and to one that
# goes on with a word already started. Tuned on recordings: 4/8 turns "hypoland" into
# "Hyprland" and changes nothing else; 2/4 and 3/6 were too weak for it.
START_BONUS = 4.0
NEXT_BONUS = 8.0
SOUNDS_CLOSE = 0.6  # a heard word this close in sound to one of the user's: decode steered too


class Steer:
    """The user's words as the recognizer's own pieces (" Judy" → " J" "u" "dy"), in a tree
    the decoder walks while it decodes.

    At each step a piece that starts one of the words gets START_BONUS, and one that goes on
    with a word already started gets NEXT_BONUS. Only pieces the decoder already weighs up:
    a start never wins over silence (blank), so no word is heard where none was said; a word
    begun can go on through a blank, or it would stop halfway ("Ju"). It only ever changes
    which of the close candidates is picked.

    Steering can start a word it can't finish ("Hypoland": the "H" won, the rest didn't).
    So the transcript is decoded twice, plainly and steered, and a steered word is kept only
    where it came out as one of the user's words, whole (merge())."""

    def __init__(self, vocab, phrases):
        piece = {t: i for i, t in vocab.items() if not t.startswith("<")}
        self.root = {}
        for phrase in phrases:
            # as written, and capitalized at a sentence's start; not lowercased: a name's
            # lowercase pieces are ordinary words' (" hy"), which would take its bonus
            for variant in {phrase, phrase[:1].upper() + phrase[1:]}:
                ids = self._pieces(piece, " " + variant)
                if not ids:
                    continue
                node = self.root
                for i in ids:
                    node = node.setdefault(i, {})

    @staticmethod
    def _pieces(piece, text):
        """The fewest vocabulary pieces that spell text, or None."""
        best = [None] * (len(text) + 1)
        best[0] = []
        for i in range(len(text)):
            if best[i] is None:
                continue
            for j in range(i + 1, min(len(text), i + 16) + 1):
                p = piece.get(text[i:j])
                if p is not None and (best[j] is None or len(best[i]) + 1 < len(best[j])):
                    best[j] = best[i] + [p]
        return best[-1]

    def pick(self, logp, best, blank, active):
        """The piece to emit: best, or a piece of the user's words close enough to it."""
        choice, score = best, logp[best]
        for node in active:
            for i in node:
                if logp[i] + NEXT_BONUS > score:
                    choice, score = i, logp[i] + NEXT_BONUS
        if best != blank:
            for i in self.root:
                if logp[i] + START_BONUS > score:
                    choice, score = i, logp[i] + START_BONUS
        return choice

    def merge(self, plain, steered, phrases):
        """plain, with the stretches where steered differs only by the user's words."""
        import difflib
        a, b = plain.split(), steered.split()
        bare = lambda w: re.sub(r"[^\w']", "", w).lower()
        known = set(phrases)
        out = []
        for op, i1, i2, j1, j2 in difflib.SequenceMatcher(None, [bare(w) for w in a], [bare(w) for w in b],
                                                          autojunk=False).get_opcodes():
            if op == "equal":
                out += a[i1:i2]  # plain's punctuation and capitals
            elif j2 > j1 and all(w.strip(".,?!;:") in known for w in b[j1:j2]):
                out += b[j1:j2]
            else:
                out += a[i1:i2]
        return " ".join(out)

    def follow(self, active, token):
        """The words still being spelled after token."""
        return [node[token] for node in active if token in node] + \
            ([self.root[token]] if token in self.root else [])


class Transcriber:
    def __init__(self, core, device):
        # The decoder runs once or twice per word with tiny inputs: two threads beat
        # many (less hand-off), and the int8 one transcribes the same as fp32.
        opts = rt.SessionOptions()
        opts.intra_op_num_threads = opts.inter_op_num_threads = 2
        cpu = ["CPUExecutionProvider"]
        self.features = rt.InferenceSession(str(PARAKEET / "nemo128.onnx"), opts, providers=cpu)
        self.decoder = rt.InferenceSession(str(PARAKEET / "decoder_joint-model.int8.onnx"), opts, providers=cpu)
        self.encoder = core.compile_model(str(PARAKEET / "encoder-int8.xml"), device)
        self.padded = device != "CPU"  # a GPU prepares each input length: keep them few
        self.speed = 0.0  # seconds of work per second of speech, as measured
        self.request = self.encoder.create_infer_request()
        self.lock = threading.Lock()  # the background warm-up and a dictation share the request
        self.steer, self.steering = None, None  # Steer for the phrases in self.steering

        self.vocab = {}
        for line in open(PARAKEET / "vocab.txt", encoding="utf-8"):
            token, i = line.rstrip("\n").rsplit(" ", 1)
            self.vocab[int(i)] = token.replace("▁", " ")
        self.blank = next(i for i, t in self.vocab.items() if t == "<blk>")
        self.size = len(self.vocab)
        shapes = {i.name: i.shape for i in self.decoder.get_inputs()}
        self.state_shape = [(shapes[n][0], 1, shapes[n][2]) for n in ("input_states_1", "input_states_2")]

    def warm(self, upto=WARM_UPTO, start=STEP):
        """The GPU spends ~1 s preparing for each input length it hasn't seen: run every
        2 s step once, so a real recording never waits for that. A CPU doesn't need it."""
        if not self.padded:
            return
        for frames in range(start, upto + 1, STEP):
            self._encode(np.zeros((1, 128, frames), np.float32), np.array([frames], np.int64))

    def _encode(self, feats, lens):
        if self.padded:
            frames = feats.shape[2]
            padded = -(-frames // STEP) * STEP  # the length input masks the padding
            feats = np.pad(feats, ((0, 0), (0, 0), (0, padded - frames)))
        with self.lock:
            out = self.request.infer({"audio_signal": feats, "length": lens})
            enc = out[self.encoder.output("outputs")].copy()
            n = int(out[self.encoder.output("encoded_lengths")][0])
        return enc[0, :, :n].T  # (time, 1024)

    def __call__(self, audio):
        """audio: float32 mono at 16 kHz. Returns the text, punctuated, the user's words
        steered toward (Steer). Each one of a second or more updates `speed`."""
        started = time.monotonic()
        text = self._hear(audio)
        if len(audio) >= RATE:
            took = (time.monotonic() - started) / (len(audio) / RATE)
            self.speed = took if not self.speed else 0.7 * self.speed + 0.3 * took
        return text

    def _hear(self, audio):
        enc = self._features_encoded(audio)
        if enc is None:
            return ""
        plain = self.text(self._decode(enc)[0])
        steer = self._steer()
        if not steer or not self._near(plain):
            return plain  # the second decode only where it could matter
        return steer.merge(plain, self.text(self._decode(enc, steer)[0]), self.steering)

    def tokens(self, audio):
        """(token ids, the encoder frame each was spoken at, frames in all). A frame is
        FRAME_S long: the gaps between words show where the speaker paused."""
        enc = self._features_encoded(audio)
        if enc is None:
            return [], [], 0
        ids, frames = self._decode(enc)
        return ids, frames, len(enc)

    def _features_encoded(self, audio):
        if len(audio) < RATE // 10:
            return None
        feats, lens = self.features.run(
            ["features", "features_lens"],
            {"waveforms": audio[None].astype(np.float32), "waveforms_lens": np.array([len(audio)], np.int64)},
        )
        return self._encode(feats, lens)

    def text(self, ids):
        text = "".join(self.vocab[i] for i in ids if not self.vocab[i].startswith("<|"))
        return re.sub(r"\A\s|\s\B|(\s)\b", lambda m: " " if m.group(1) else "", text).strip()

    def _near(self, text):
        """Whether text has a word (or two) that sounds like one of the user's words."""
        import difflib
        from .words import sound
        heard = text.split()
        spans = {" ".join(heard[i:i + n]) for n in (1, 2) for i in range(len(heard) - n + 1)}
        letters = lambda t: re.sub(r"[^a-z]", "", t.lower())
        for phrase in self.steering:
            key, spelled = sound(phrase), letters(phrase)
            for span in spans:
                # spelled alike ("hypoland", "Judi"), or the same sounds, where the sounds are
                # enough to go on ("G V": "Bob" is just "b", which "be" has too)
                if difflib.SequenceMatcher(None, spelled, letters(span)).ratio() >= SOUNDS_CLOSE or \
                        (len(key) >= 2 and sound(span) == key):
                    return True
        return False

    def _steer(self):
        from . import words
        phrases = words.steering()
        if phrases != self.steering:
            self.steer = Steer(self.vocab, phrases) if phrases else None
            self.steering = phrases
        return self.steer

    def _decode(self, enc, steer=None):
        # Greedy TDT: at each frame the joint network gives a token (or blank) and how
        # many frames to skip next. Up to 10 tokens per frame.
        active = []
        state = [np.zeros(s, np.float32) for s in self.state_shape]
        tokens, frames, t, emitted = [], [], 0, 0
        length = np.array([1], np.int32)
        while t < len(enc):
            out, s1, s2 = self.decoder.run(
                ["outputs", "output_states_1", "output_states_2"],
                {
                    "encoder_outputs": enc[t][None, :, None],
                    "targets": np.array([[tokens[-1] if tokens else self.blank]], np.int32),
                    "target_length": length,
                    "input_states_1": state[0],
                    "input_states_2": state[1],
                },
            )
            out = out.reshape(-1)
            token, step = int(out[: self.size].argmax()), int(out[self.size :].argmax())
            if steer:
                token = steer.pick(out[: self.size], token, self.blank, active)
                if token != self.blank:
                    active = steer.follow(active, token)
            if token != self.blank:
                state = [s1, s2]
                tokens.append(token)
                frames.append(t)
                emitted += 1
            if step > 0:
                t += step
                emitted = 0
            elif token == self.blank or emitted == 10:
                t += 1
                emitted = 0
        return tokens, frames
