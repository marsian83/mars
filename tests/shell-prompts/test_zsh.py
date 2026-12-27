import os
import shutil
import unittest
from pathlib import Path

from shells import REPO, ShellTest

OH_MY_ZSH = Path.home() / ".oh-my-zsh"
TEMPLATE = REPO / "theme/templates/zsh"
SUGGESTIONS = "zsh-autosuggestions/zsh-autosuggestions.zsh"
COLOURS = "zsh-syntax-highlighting/zsh-syntax-highlighting.zsh"
EARLIER = ["echo one two", "echo three four", "echo five six"]
GREEN = "\x1b[32m"


@unittest.skipUnless(shutil.which("zsh") and OH_MY_ZSH.is_dir(), "needs zsh and Oh My Zsh")
class Zsh(ShellTest):
    def setUp(self):
        super().setUp()
        (self.home / ".oh-my-zsh").symlink_to(OH_MY_ZSH)
        self.env |= {"ZSH_CACHE_DIR": str(self.home / ".cache/oh-my-zsh"), "DISABLE_AUTO_UPDATE": "true"}
        self.write(".zshrc", (REPO / "zsh/.zshrc").read_text())
        self.write(".zsh_history", "".join(f": 1700000000:0;{line}\n" for line in EARLIER))
        self.changes = 0

    def switches(self, suggest="on", colour="on", theme="robbyrussell"):
        self.changes += 1
        text = TEMPLATE.read_text()
        for name, value in (("zsh_prompt", theme), ("zsh_suggest", suggest), ("zsh_colour", colour), ("fg_4", "#808080")):
            text = text.replace("{{%s}}" % name, value)
        self.assertNotIn("{{", text)
        file = self.write(".config/mars/theme/zsh", text)
        os.utime(file, (self.changes, self.changes))

    def zsh(self):
        shell = self.open(["zsh", "-i"])
        shell.after()
        return shell

    def suggests(self, shell, which=0):
        whole = EARLIER[which]
        return shell.goes_on_with(whole.rsplit(" ", 1)[0], whole)

    def colours(self, shell):
        green = GREEN in shell.drawn("true")
        shell.after()
        return green

    def test_suggests_and_colours_until_told_otherwise(self):
        shell = self.zsh()
        self.assertTrue(self.suggests(shell))
        self.assertTrue(self.colours(shell))

    def test_each_switch_works_on_its_own(self):
        self.switches(suggest="off")
        shell = self.zsh()
        self.assertFalse(self.suggests(shell))
        self.assertTrue(self.colours(shell))
        self.switches(colour="off")
        shell = self.zsh()
        self.assertTrue(self.suggests(shell, 1))
        self.assertFalse(self.colours(shell))

    def test_an_open_shell_follows_from_its_next_prompt(self):
        self.switches()
        shell = self.zsh()
        self.assertTrue(self.suggests(shell, 0))
        self.switches(suggest="off", colour="off")
        shell.after()
        self.assertFalse(self.suggests(shell, 1))
        self.assertFalse(self.colours(shell))
        self.switches()
        shell.after()
        self.assertTrue(self.suggests(shell, 2))
        self.assertTrue(self.colours(shell))

    def test_what_was_switched_off_by_hand_stays_off(self):
        self.switches()
        shell = self.zsh()
        shell.after("typeset -g _ZSH_AUTOSUGGEST_DISABLED")
        self.switches(theme="agnoster")
        shell.after()
        self.assertFalse(self.suggests(shell))
        self.switches(suggest="off")
        shell.after()
        self.switches()
        shell.after()
        self.assertFalse(self.suggests(shell))

    def test_a_switch_wins_over_the_persons_own_lines_and_puts_them_back(self):
        self.write(".zshrc", (REPO / "zsh/.zshrc").read_text() + "ZSH_HIGHLIGHT_MAXLENGTH=300\n")
        self.switches(colour="off")
        shell = self.zsh()
        self.assertFalse(self.colours(shell))
        shell.after("source ~/.zshrc")
        self.assertFalse(self.colours(shell))
        self.switches()
        shell.after()
        self.assertTrue(self.colours(shell))
        self.assertEqual(shell.says("echo $ZSH_HIGHLIGHT_MAXLENGTH"), "300")

    def test_the_plugins_still_have_the_names_the_switches_use(self):
        plugins = OH_MY_ZSH / "custom/plugins"
        self.assertIn("${+_ZSH_AUTOSUGGEST_DISABLED}", (plugins / SUGGESTIONS).read_text())
        self.assertIn("ZSH_HIGHLIGHT_MAXLENGTH", (plugins / COLOURS).read_text())
