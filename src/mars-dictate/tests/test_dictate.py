"""Dictation without its models: corrections done by rule, what goes into the field and the history
when the field stops taking text, sound lowered across a PipeWire restart, and the model download."""

import contextlib
import io
import json
import os
import queue
import shutil
import sys
import tempfile
import threading
import types
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

HOME = Path(tempfile.mkdtemp(prefix="mars-dictate-test."))
unittest.addModuleCleanup(shutil.rmtree, HOME, ignore_errors=True)
for name in ("HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"):
    os.environ[name] = str(HOME)
sys.modules["onnxruntime"] = types.ModuleType("onnxruntime")  # no test may load a model
sys.path.insert(0, os.environ.get("MARS_DICTATE_DIR") or str(Path(__file__).resolve().parents[1]))

import fetch  # noqa: E402
from mars_dictate import daemon, insert, lower, models, session, words  # noqa: E402
from mars_dictate.cleanup import fix_simple  # noqa: E402


class Words(unittest.TestCase):
    def test_a_word_with_a_comment_mark_is_still_there_after_the_next_one(self):
        self.assertTrue(words.add("#todo", "TODO"))
        self.assertTrue(words.add("mars", "Mars"))
        self.assertEqual(sorted(words.entries()), [("mars", "Mars"), ("todo", "TODO")])
        self.assertFalse(words.add("# ", "nothing"))
        self.assertTrue(words.forget("#todo"))
        self.assertEqual(words.entries(), [("mars", "Mars")])


class Corrections(unittest.TestCase):
    def check(self, pairs):
        for said, want in pairs.items():
            with self.subTest(said):
                self.assertEqual(fix_simple(said), want)

    def test_a_number_word_is_replaced_whole(self):
        self.check({
            "It costs sixty, sorry, fifty.": "It costs fifty.",
            "at fourteen, sorry, six": "at six",
            "sixteen, sorry, two": "two",
            "sixty, sorry, 50": "50",
            "the fourteenth, sorry, sixth": "the sixth",
            "in nineteen ninety, sorry, eighty": "in eighty",
            "nineteen eighty four, sorry, eighty five": "eighty five",
            "twenty twenty four, sorry, twenty five": "twenty five",
            "the twenty-first, sorry, twenty-second": "the twenty-second",
        })

    def test_the_unit_after_a_number_word_carries_over(self):
        self.check({
            "fourteen GB, sorry, six": "six GB",
            "sixty percent, sorry, fifty": "fifty percent",
            "twenty six GB, sorry, twenty seven": "twenty seven GB",
        })

    def test_the_question_mark_stays_on_the_corrected_sentence(self):
        self.check({
            "I went home. Move it to five? Sorry, six tomorrow.": "I went home. Move it to six tomorrow?",
            "Move it to five? Sorry, six tomorrow. Then call.": "Move it to six tomorrow? Then call.",
            "Move it to five? Sorry, six? I went home.": "Move it to six? I went home.",
            "Move it to 4? Sorry, 5.5 today. Bye.": "Move it to 5.5 today? Bye.",
        })


class Field(unittest.TestCase):
    """insert.py on a made-up field: `takes` and `breaks` say, one after the other, whether it
    takes the next piece of text and the next Shift+Enter."""

    def setUp(self):
        self.field, self.pasted, self.takes, self.breaks = [], [], [], []
        for name, stand_in in {
            "_ask": self.ask, "shift_enter": self.shift_enter, "_focused_class": lambda: "code",
            "paste": lambda text: not self.pasted.append(text),
        }.items():
            patch = mock.patch.object(insert, name, stand_in)
            patch.start()
            self.addCleanup(patch.stop)

    def ask(self, request):
        if not self.takes.pop(0):
            return False
        self.field.append(request.removeprefix(b"\x01now\n").decode())
        return True

    def shift_enter(self):
        if not self.breaks.pop(0):
            return False
        self.field.append("\n")
        return True


class Typing(Field):
    def test_only_what_is_left_is_pasted_when_a_line_break_fails(self):
        self.takes, self.breaks = [True, True], [False, False]
        self.assertEqual(insert.type_text("one\ntwo\nthree", True), "paste")
        self.assertEqual(("".join(self.field), self.pasted), ("one", ["\ntwo\nthree"]))

    def test_only_what_is_left_is_pasted_when_a_later_line_is_refused(self):
        self.takes, self.breaks = [True, False], [True]
        self.assertEqual(insert.type_text("one\ntwo\nthree", True), "paste")
        self.assertEqual(("".join(self.field), self.pasted), ("one\n", ["two\nthree"]))

    def test_only_what_is_left_is_pasted_when_a_long_text_stops_half_way(self):
        text = "word " * 1500
        self.takes, self.breaks = [True, False], []
        self.assertEqual(insert.type_text(text), "paste")
        self.assertEqual("".join(self.field + self.pasted), text)

    def test_a_field_that_takes_everything_gets_nothing_pasted(self):
        self.takes, self.breaks = [True, True], [True]
        self.assertEqual(insert.type_text("one\ntwo", True), "commit")
        self.assertEqual(("".join(self.field), self.pasted), ("one\ntwo", []))


class Done(Exception):
    """Ends Daemon._work once its one job is done."""


def idle_daemon():
    """A Daemon with none of its threads, models or sockets."""
    made = daemon.Daemon.__new__(daemon.Daemon)
    made.models = mock.Mock(error=None)
    made.session, made.last, made.working, made.dictations = None, "", 1, 1
    made.tapped = made.last_used = made.last_heard = 0.0
    made.ending = made.dropped_for_memory = False
    made.hearing, made.kept = queue.Queue(), []
    made._keep = made.kept.append
    return made


class EndOfDictation(Field):
    def finish(self, live, rest, before=""):
        """A dictation whose `live` pieces were ready while talking and whose `rest` is left at key up."""
        made = idle_daemon()
        talk = mock.Mock(before=before, typed_text="", typed=0, handed="", shown="", told="", into_field=True,
                         recording=True, live_lock=threading.Lock())
        talk.said.return_value = talk.untyped.return_value = ""
        talk.rec.held.return_value = 1.0
        with mock.patch.multiple(daemon, indicator=mock.DEFAULT, log=mock.DEFAULT) as fakes, \
                mock.patch.object(daemon.settings, "get", return_value=False):
            for piece in live:
                talk.typed_text += piece
                talk.typed += 1
                talk.take_ready.return_value = piece
                made._live(talk)
            talk.untyped.return_value = rest
            made.jobs = mock.Mock()
            made.jobs.get.side_effect = [talk, Done]
            with self.assertRaises(Done):
                made._work()
            self.shown = [call[0] for call in fakes["indicator"].method_calls]
        return made

    def test_all_of_it_is_kept_when_focus_moves_while_talking(self):
        self.takes = [True, False, False]
        made = self.finish(["One.", " Two."], " Three.")
        self.assertEqual((self.field, self.pasted), (["One."], [" Two. Three."]))
        self.assertEqual((made.last, made.kept), ("One. Two. Three.", ["One. Two. Three."]))

    def test_all_of_it_is_kept_when_focus_moves_before_key_up(self):
        self.takes = [True, False, False]
        made = self.finish(["One."], " Two.")
        self.assertEqual((self.field, self.pasted), (["One."], [" Two."]))
        self.assertEqual((made.last, made.kept), ("One. Two.", ["One. Two."]))

    def test_all_of_it_is_kept_when_focus_moves_with_nothing_left_to_type(self):
        self.takes = [True, False]
        made = self.finish(["One."], "")
        self.assertEqual((self.field, self.pasted, self.shown), (["One."], [], ["done"]))
        self.assertEqual((made.last, made.kept), ("One.", ["One."]))

    def test_a_line_typed_while_talking_is_not_typed_again_at_key_up(self):
        self.takes, self.breaks = [True, False], [False, False]
        self.finish(["One.\nTwo."], " Three.", before=None)
        self.assertEqual((self.field, self.pasted), (["One."], ["\nTwo. Three. "]))

    def test_a_line_break_left_over_alone_is_typed(self):
        self.takes, self.breaks = [True, False], [False]
        made = self.finish(["One.\n"], "", before=None)
        self.assertEqual((self.field, self.pasted, made.kept), (["One."], ["\n"], ["One.\n"]))

    def test_silence_is_not_kept(self):
        self.takes = [False]
        made = self.finish([], "")
        self.assertEqual((self.pasted, self.shown, made.last, made.kept), ([], ["hide"], "", []))


class LowMemory(unittest.TestCase):
    def test_hearing_works_again_once_a_key_press_loads_speech_to_text(self):
        made = idle_daemon()
        made.working = 0
        made.models.ready.is_set.return_value = True
        made._check_mic = lambda session: None
        with mock.patch.multiple(daemon, Session=mock.DEFAULT, Recorder=mock.DEFAULT, insert=mock.DEFAULT,
                                 indicator=mock.DEFAULT, lower=mock.DEFAULT, esc=mock.DEFAULT) as fakes, \
                mock.patch("mars_dictate.hear.hear_file", return_value=[["hi", 0.0]]):
            fakes["indicator"].repeats.return_value = False
            made.check_memory(0.01)
            made.start()
            made.session = None
            made.sock = mock.Mock()
            made.sock.sendto.side_effect = Done
            made.hearing.put(("hear 7 /clip.wav", "/sender"))
            with self.assertRaises(Done):
                made._hear()
        self.assertEqual(json.loads(made.sock.sendto.call_args.args[0]), {"id": "7", "words": [["hi", 0.0]]})


class ModelLoad(unittest.TestCase):
    def test_a_dictation_ends_at_once_when_the_model_load_failed(self):
        held = models.Models()
        failed = []
        with mock.patch.object(held, "_core", side_effect=RuntimeError("broken file")), \
                contextlib.redirect_stdout(io.StringIO()):
            held.ensure()
            held.loading.join()
        talk = session.Session(held, mock.Mock())
        self.addCleanup(talk.cleanups.put, None)

        def finish():
            try:
                talk.finish()
            except RuntimeError as e:
                failed.append(str(e))

        ending = threading.Thread(target=finish, daemon=True)
        ending.start()
        ending.join(5)
        self.assertEqual(failed, ["models not ready: broken file"])

    def test_a_dictation_waits_for_a_load_under_way(self):
        held = models.Models()
        go = threading.Event()

        def load():
            go.wait(5)
            held.ready.set()

        with mock.patch.object(held, "_load_asr", load):
            held.ensure()
        self.assertFalse(held.loaded(0.01))
        go.set()
        self.assertTrue(held.loaded(5))


PW_MON = """#!/bin/sh
echo >>"$RUNS"
[ "$(wc -l <"$RUNS")" = 1 ] && exit
printf 'added:\\n\\ttype: PipeWire:Interface:Node/3\\n'
exec sleep 60
"""


class Watching(unittest.TestCase):
    def setUp(self):
        self.addCleanup(self.let_end, set(threading.enumerate()))

    def let_end(self, others):
        for thread in set(threading.enumerate()) - others:
            thread.join(5)

    def test_a_stream_is_seen_after_pipewire_restarts(self):
        fakes = Path(tempfile.mkdtemp(dir=HOME))
        (fakes / "pw-mon").write_text(PW_MON)
        (fakes / "pw-mon").chmod(0o755)
        env = {"PATH": f"{fakes}:/usr/bin:/bin", "RUNS": str(fakes / "runs")}
        seen = threading.Event()
        with mock.patch.multiple(lower, ENV=env, _scan=seen.set), \
                mock.patch.dict(lower._remembered, {"application.name:Music": [1.0, 0.4]}):
            with lower._lock:
                lower._watch(0)
            again = seen.wait(5)
            lower._remembered.clear()
            with lower._lock:
                lower._watch()
        self.assertTrue(again)
        self.assertIsNone(lower._watcher)

    def test_pw_mon_that_keeps_ending_is_started_less_and_less_often(self):
        fakes = Path(tempfile.mkdtemp(dir=HOME))
        (fakes / "pw-mon").symlink_to("/bin/true")
        up = [0, 0, 0, 0, 0, 0, lower.STAYED_S, 0]
        clock = mock.Mock()
        clock.monotonic.side_effect = [now for seconds in up for now in (0, seconds)]
        waits, done = [], threading.Event()

        def sleep(seconds):
            if seconds == lower.SETTLE_S:
                return
            waits.append(seconds)
            if len(waits) == len(up):
                lower._remembered.clear()
                done.set()

        clock.sleep = sleep
        with mock.patch.multiple(lower, ENV={"PATH": str(fakes)}, _scan=mock.DEFAULT, time=clock), \
                mock.patch.dict(lower._remembered, {"application.name:Music": [1.0, 0.4]}):
            with lower._lock:
                lower._watch()
            self.assertTrue(done.wait(10))
            with lower._lock:
                lower._watch()
        self.assertEqual(waits, [2, 4, 8, 16, 32, 60, 2, 4])


class Download(unittest.TestCase):
    def setUp(self):
        self.dest = Path(tempfile.mkdtemp(dir=HOME)) / "vocab.txt"
        self.progress = mock.Mock()

    def test_a_file_cut_off_just_before_its_rename_is_finished(self):
        part = self.dest.with_name("vocab.txt.part")
        part.write_bytes(b"whole")
        refused = urllib.error.HTTPError("https://host.example/vocab.txt", 416, "Range Not Satisfiable", None, None)
        self.addCleanup(refused.close)
        with mock.patch.object(fetch.urllib.request, "urlopen", side_effect=refused):
            fetch.fetch("https://host.example/vocab.txt", self.dest, 5, self.progress)
        self.assertEqual(self.dest.read_bytes(), b"whole")
        self.assertFalse(part.exists())

    def test_a_part_longer_than_the_file_is_started_again(self):
        part = self.dest.with_name("vocab.txt.part")
        part.write_bytes(b"far too long")
        asked = []

        def answer(request):
            asked.append(request.get_header("Range"))
            whole = io.BytesIO(b"whole")
            whole.status = 200
            return whole

        with mock.patch.object(fetch.urllib.request, "urlopen", answer):
            fetch.fetch("https://host.example/vocab.txt", self.dest, 5, self.progress)
        self.assertEqual((self.dest.read_bytes(), asked), (b"whole", [None]))
        self.assertEqual(sum(call.args[0] for call in self.progress.add.call_args_list), 5 - len(b"far too long"))


if __name__ == "__main__":
    unittest.main()
