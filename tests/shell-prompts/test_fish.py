import json
import os
import re
import shutil
import unittest

from shells import REPO, ShellTest, plain

FISH = shutil.which(os.environ.get("FISH", "fish"))
PICKS = [prompt["id"] for prompt in json.loads((REPO / "theme/prompts/fish.json").read_text())["prompts"]]
WRITTEN_BY = REPO / "src/mars-shell/core/daemon/src/modules/terminal/fish_files.rs"
FUNCTIONS = ".local/share/fish/vendor_functions.d/fish_prompt.fish"
CONF = ".local/share/fish/vendor_conf.d/mars-terminal.fish"
EARLIER = "echo one two"
EARLIER_STILL = "echo three four"


def loads(prompt):
    body = re.search(r'fn prompt_body.*?format!\(\s*"(.*?)"\s*\)', WRITTEN_BY.read_text(), re.S)[1]
    return re.sub(r"\\\n\s*", "", body).replace("\\n", "\n").replace("{id}", prompt)


@unittest.skipUnless(FISH, "needs fish")
class Fish(ShellTest):
    def setUp(self):
        super().setUp()
        self.write(".config/fish/config.fish", "set -g fish_greeting\n")
        self.write(".local/share/fish/fish_history", "".join(f"- cmd: {line}\n  when: 1700000000\n" for line in (EARLIER, EARLIER_STILL)))

    def fish(self):
        shell = self.open([FISH, "-i"])
        shell.after()
        return shell

    def test_every_prompt_in_the_list_loads(self):
        own = self.fish().says("functions fish_prompt | string collect")
        for pick in PICKS[1:]:
            with self.subTest(pick):
                self.write(FUNCTIONS, loads(pick))
                shell = self.fish()
                self.assertNotEqual(shell.says("functions fish_prompt | string collect"), own)
                self.assertNotIn("no such file", shell.says(f"status get-file prompts/{pick}.fish").lower())

    def test_a_prompt_fish_dropped_leaves_its_default(self):
        own = self.fish().says("fish_prompt")
        self.write(FUNCTIONS, loads("dropped"))
        self.assertEqual(plain(self.fish().says("fish_prompt")), plain(own))

    def test_the_persons_own_prompt_wins(self):
        self.write(FUNCTIONS, loads("arrow"))
        self.write(".config/fish/functions/fish_prompt.fish", "function fish_prompt; echo mine; end\n")
        self.assertEqual(plain(self.fish().says("fish_prompt")), "mine")

    def test_suggestions_go_off_with_the_file(self):
        self.assertTrue(self.fish().goes_on_with("echo one", EARLIER))
        self.write(CONF, "set -g fish_autosuggestion_enabled 0\n")
        self.assertFalse(self.fish().goes_on_with("echo three", EARLIER_STILL))
