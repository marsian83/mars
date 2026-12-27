import json
import os
import re
import shutil
import signal
import subprocess
import time
import unittest
from pathlib import Path

from shells import REPO, ShellTest, plain

STOCK = "alias ls='ls --color=auto'\nPS1='[\\u@\\h \\W]\\$ '\n"
RED, GREEN = "\x1b[31m", "\x1b[32m"
GHOSTTY = Path("/usr/share/ghostty/shell-integration/bash")
CONF = REPO / "bash/ghostty-prompt.conf"
COMMAND = CONF.read_text().removeprefix("env = PROMPT_COMMAND=").rstrip("\n")
OWN_PROMPT = REPO / "src/mars-shell/core/daemon/src/modules/terminal/own_prompt/finding.rs"
GIT = shutil.which("git")


class Bash(ShellTest):
    def setUp(self):
        super().setUp()
        share = self.root / "mars/share/mars"
        share.mkdir(parents=True)
        (share / "bash").symlink_to(REPO / "bash")
        self.env |= {"MARS_PREFIX": str(self.root / "mars"), "PROMPT_COMMAND": COMMAND}
        self.write(".bashrc", STOCK)
        self.pick("chevron")

    def pick(self, prompt):
        self.write(".config/mars/theme/bash", f"{prompt}\n")

    def bash(self, folder=None, *args, **env):
        return self.open(["bash", *args], folder, **env)

    def git_stand_in(self, script):
        folder = self.root / "bin"
        folder.mkdir()
        (folder / "git").write_text(f"#!/bin/sh\necho \"$*\" >>{self.root}/asked\n{script}\nexec {GIT} \"$@\"\n")
        (folder / "git").chmod(0o755)
        return {"PATH": f"{folder}:/usr/bin"}

    def asked_for_a_prompt(self, shell, first=":"):
        log = self.root / "asked"
        return shell.says(f": >{log}; {first}; _mars_prompt_draw 0; cat {log}").splitlines()

    def assertPrompt(self, said, prompt):
        self.assertIn(prompt, plain(said).replace("\r", ""))


class Listed(unittest.TestCase):
    def test_settings_offers_the_prompts_the_script_has(self):
        offered = json.loads((REPO / "theme/prompts/bash.json").read_text())
        drawn = re.findall(r"^    (\w+)\) PS1=", (REPO / "bash/prompt.bash").read_text(), re.M)
        self.assertEqual([prompt["id"] for prompt in offered["prompts"]], [offered["default"], *drawn])

    def test_settings_and_the_script_know_the_same_stock_prompts(self):
        finds = re.search(r"BASH_STOCK_PROMPTS.*?= \[(.*?)\];", OWN_PROMPT.read_text())[1]
        draws = re.search(r"for stock in (.*?); do", (REPO / "bash/prompt.bash").read_text())[1]
        self.assertEqual(re.findall(r'r"(.*?)"', finds), re.findall(r"'(.*?)'", draws))


class Prompts(Bash):
    def prompts(self, folder):
        shown = {}
        for prompt in ("arrow", "chevron", "stacked", "frame", "blocks", "quiet"):
            self.pick(prompt)
            said = plain(self.bash(folder).after()).replace("\r", "")
            shown[prompt] = said.split("echo HEA")[-2].split("\n", 1)[1]
        name, host = subprocess.run(["bash", "--norc", "-ic", r"p='\u \h'; echo ${p@P}"], text=True,
                                    capture_output=True, env=self.env).stdout.split()
        shown["frame"] = shown["frame"].replace(f"{name}@{host}", "alice@laptop")
        return shown

    def test_in_a_folder_without_git(self):
        self.assertEqual(self.prompts(self.home), {
            "arrow": "➜  ~ ", "chevron": "~ ❯ ", "stacked": "\n~\n❯ ",
            "frame": "╭─alice@laptop ~\n╰─$ ", "blocks": " ~ \ue0b0 ", "quiet": "~ $ ",
        })

    def test_in_a_repo(self):
        self.assertEqual(self.prompts(self.repo()), {
            "arrow": "➜  work git:(main) ", "chevron": "~/work main ❯ ", "stacked": "\n~/work  main\n❯ ",
            "frame": "╭─alice@laptop ~/work ‹main›\n╰─$ ", "blocks": " ~/work \ue0b0 \ue0a0 main \ue0b0 ",
            "quiet": "work $ ",
        })

    def test_in_a_repo_with_changes(self):
        repo = self.repo()
        (repo / "new").touch()
        self.assertEqual(self.prompts(repo), {
            "arrow": "➜  work git:(main) ✗ ", "chevron": "~/work main* ❯ ", "stacked": "\n~/work  main*\n❯ ",
            "frame": "╭─alice@laptop ~/work ‹main*›\n╰─$ ", "blocks": " ~/work \ue0b0 \ue0a0 main ● \ue0b0 ",
            "quiet": "work $ ",
        })

    def test_red_while_the_last_command_failed(self):
        shell = self.bash()
        self.assertIn(f"{GREEN}❯", shell.after("true"))
        self.assertIn(f"{RED}❯", shell.after("false"))
        self.assertIn(f"{RED}❯", shell.after("false\n"))
        self.assertIn("code 3", shell.after("(exit 3)\necho code $?"))

    def test_bashs_own_when_nothing_or_an_unknown_one_is_picked(self):
        for text in ("bash\n", "", "gone\n"):
            self.write(".config/mars/theme/bash", text)
            self.assertPrompt(self.bash().after(), " ~]$ ")
        (self.home / ".config/mars/theme/bash").unlink()
        said = self.bash().after()
        self.assertPrompt(said, " ~]$ ")
        self.assertNotIn("No such file", said)

    def test_an_open_shell_keeps_its_prompt(self):
        shell = self.bash()
        shell.after()
        self.pick("quiet")
        self.assertPrompt(shell.after("true"), "~ ❯ ")
        self.assertPrompt(self.bash().after(), "~ $ ")


class Git(Bash):
    def test_one_question_that_takes_no_lock_and_starts_nothing_of_the_repos(self):
        shell = self.bash(self.repo(), **self.git_stand_in(""))
        shell.after()
        question, = self.asked_for_a_prompt(shell)
        self.assertTrue(question.startswith("--no-optional-locks -c core.fsmonitor=false status "), question)

    def test_quiet_never_asks(self):
        self.pick("quiet")
        shell = self.bash(self.repo(), **self.git_stand_in(""))
        shell.after()
        self.assertEqual(self.asked_for_a_prompt(shell), [])

    def test_no_commit_no_branch_and_no_git(self):
        fresh = self.home / "fresh"
        fresh.mkdir()
        self.git(fresh, "init", "-q", "-b", "start")
        self.assertPrompt(self.bash(fresh).after(), "~/fresh start ❯ ")
        repo = self.repo()
        self.git(repo, "checkout", "-q", "--detach")
        commit = subprocess.run([GIT, "-C", repo, "rev-parse", "--short", "HEAD"], text=True,
                                capture_output=True, env=self.env).stdout.strip()
        self.assertPrompt(self.bash(repo).after(), f"~/work {commit} ❯ ")
        without = self.root / "without"
        without.mkdir()
        (without / "timeout").symlink_to("/usr/bin/timeout")
        said = self.open(["/usr/bin/bash"], repo, PATH=str(without)).after()
        self.assertPrompt(said, "~/work ❯ ")
        self.assertNotIn("not found", said)

    def test_a_clone_of_an_empty_repo(self):
        empty = self.home / "empty"
        empty.mkdir()
        self.git(empty, "init", "-q", "--bare", "-b", "main")
        self.git(self.home, "clone", "-q", "empty", "clone")
        self.assertPrompt(self.bash(self.home / "clone").after(), "~/clone main ❯ ")

    def test_names_are_shown_and_never_run(self):
        branch = "x$(touch${IFS}ran)`touch${IFS}ran`\\u"[:-2]
        repo = self.repo("a $(touch ran) `touch ran` \\u", branch=branch)
        for prompt in ("arrow", "chevron", "stacked", "frame", "blocks"):
            self.pick(prompt)
            shell = self.bash(repo)
            self.assertPrompt(shell.after("true"), branch)
            self.assertPrompt(shell.after("true"), "a $(touch ran) `touch ran` \\u")
        self.assertEqual(sorted(p.name for p in repo.iterdir()), [".git", "first"])
        self.assertFalse((self.home / "ran").exists())

    def test_a_slow_repo_is_left_after_the_limit_and_nothing_stays(self):
        marker = f"987.{os.getpid()}"
        env = self.git_stand_in(f'case "$*" in *status*) sleep {marker} ;; esac')
        repo = self.repo()
        (repo / "new").touch()
        shell = self.bash(repo, **env)
        start = time.monotonic()
        self.assertPrompt(shell.after(), "~/work main ❯ ")
        self.assertLess(time.monotonic() - start, 30)
        self.assertEqual(subprocess.run(["pgrep", "-f", f"sleep {marker}"]).returncode, 1)
        question, = self.asked_for_a_prompt(shell)
        self.assertIn(" symbolic-ref ", question)
        (self.home / "link").symlink_to(repo)
        through_a_link, = self.asked_for_a_prompt(shell, "cd ~/link")
        self.assertIn(" symbolic-ref ", through_a_link)
        self.git(repo, "init", "-q", "inner")
        self.assertIn(" status ", self.asked_for_a_prompt(shell, "cd inner")[0])
        self.assertIn(" status ", self.asked_for_a_prompt(shell, "cd ..; _mars_prompt_slow[$(pwd -P)]=0")[0])

    def test_slow_outside_a_repo_says_nothing_about_the_repos_below(self):
        env = self.git_stand_in(f'case "$PWD" in {self.home}) sleep 1 ;; esac')
        (self.repo() / "new").touch()
        shell = self.bash(None, **env)
        shell.after()
        self.assertPrompt(shell.after("cd work"), "~/work main* ❯ ")

    def test_a_folder_that_was_deleted(self):
        shell = self.bash(self.repo())
        shell.after()
        said = shell.after("_mars_prompt_slow[/x]=1; mkdir gone; cd gone; rmdir ../gone")
        self.assertNotIn("retrieving", said)

    def test_ctrl_c_while_git_is_slow(self):
        shell = self.bash(self.repo(), **self.git_stand_in('case "$*" in *status*) sleep 0.2 ;; esac'))
        shell.after()
        os.write(shell.screen, b"true\n")
        time.sleep(0.1)
        os.write(shell.screen, b"\x03")
        self.assertPrompt(shell.after("true"), "~/work main ❯ ")


class Beside(Bash):
    def test_bash_in_bash(self):
        shell = self.bash()
        shell.after()
        self.assertPrompt(shell.after("bash"), "~ ❯ ")
        self.assertPrompt(shell.after("bash -l"), "~ ❯ ")
        self.assertEqual(shell.says("echo $SHLVL"), "3")

    def test_a_login_shell(self):
        self.write(".bash_profile", "[[ -f ~/.bashrc ]] && . ~/.bashrc\n")
        self.assertPrompt(self.bash(None, "-l").after(), "~ ❯ ")

    @unittest.skipUnless(shutil.which("tmux"), "needs tmux")
    def test_a_tmux_started_from_it(self):
        shell = self.bash(None, SHELL="/usr/bin/bash", TMUX_TMPDIR=str(self.root))
        shell.after()
        shell.after("tmux -f /dev/null new-session -d")
        self.addCleanup(subprocess.run, ["tmux", "kill-server"], env=self.env | {"TMUX_TMPDIR": str(self.root)})
        for _ in range(100):
            shown = shell.says("tmux capture-pane -p")
            if "~ ❯" in shown:
                return
            time.sleep(0.1)
        self.fail(shown)

    @unittest.skipUnless(GHOSTTY.exists(), "needs Ghostty's shell integration")
    def test_ghosttys_marks(self):
        shell = self.bash(None, "--posix", ENV=str(GHOSTTY / "ghostty.bash"), GHOSTTY_BASH_INJECT="1",
                          GHOSTTY_SHELL_FEATURES="title")
        for command in ("true", "true\n"):
            self.assertRegex(shell.after(command), "\x1b]133;P;k=i\x07.*❯.*\x1b]133;B\x07")
        self.assertIn("\x1b]133;D;1;", shell.after("false"))
        self.assertPrompt(shell.after("bash"), "~ ❯ ")

    @unittest.skipUnless(GHOSTTY.exists(), "needs bash-preexec, which Ghostty carries")
    def test_bash_preexec(self):
        self.write(".bashrc", STOCK + f". {GHOSTTY}/bash-preexec.sh\n"
                   "preexec() { echo \"before $1\"; }\nprecmd() { echo \"after $?\"; }\n")
        shell = self.bash()
        shell.after()
        said = plain(shell.after("false"))
        self.assertIn("after 1", said)
        self.assertIn("~ ❯ ", said)
        self.assertIn("before echo hi", plain(shell.after("echo hi")))

    def test_the_persons_own_prompt_stays(self):
        self.write(".bashrc", STOCK + "PS1='mine> '\n")
        shell = self.bash()
        self.assertPrompt(shell.after("true"), "mine> ")
        self.write(".bashrc", STOCK + "theirs() { PS1='theirs> '; }\nPROMPT_COMMAND+=(theirs)\n")
        shell = self.bash()
        shell.after()
        self.assertPrompt(shell.after("true"), "theirs> ")
        self.write(".bashrc", STOCK + "shopt -u promptvars\n")
        self.assertPrompt(self.bash().after(), " ~]$ ")

    def test_their_prompt_commands_run_once_each_time_with_the_status(self):
        count = "seen() { echo \"seen $?\"; }\n"
        for line in ("PROMPT_COMMAND+=(seen)", 'PROMPT_COMMAND="$PROMPT_COMMAND; seen"',
                     'PROMPT_COMMAND="seen; $PROMPT_COMMAND"'):
            for term in ("xterm-256color", "dumb"):
                with self.subTest(line=line, term=term):
                    self.write(".bashrc", STOCK + count + line + "\n")
                    shell = self.bash(None, TERM=term)
                    shell.after()
                    for _ in range(2):
                        said = plain(shell.after("(exit 4)"))
                        self.assertEqual(said.count("seen 4"), 1, said)
                        self.assertIn("~ ❯ ", said)

    def test_one_that_replaces_ours_switches_it_off_quietly(self):
        self.write(".bashrc", STOCK + "PROMPT_COMMAND='history -a'\n")
        self.assertPrompt(self.bash().after("true"), " ~]$ ")

    def test_loading_bashrc_again(self):
        self.write(".bashrc", STOCK + "PROMPT_COMMAND+=(true)\n")
        shell = self.bash()
        shell.after()
        shell.after(". ~/.bashrc")
        self.assertPrompt(shell.after(". ~/.bashrc"), "~ ❯ ")

    def test_only_entries_we_know_are_moved(self):
        shell = self.bash()
        shell.after()
        self.assertEqual(shell.says('echo "${#PROMPT_COMMAND[@]} ${#_mars_prompt_others[@]}"'), "1 1")
        self.write(".bashrc", STOCK + "PROMPT_COMMAND+=(true)\n")
        shell = self.bash()
        shell.after()
        self.assertEqual(shell.says('echo "${#PROMPT_COMMAND[@]} ${#_mars_prompt_others[@]}"'), "3 0")

    def test_a_moved_entry_that_comes_back_runs_once(self):
        hook = "PROMPT_COMMAND+=('__ghostty_hook 2>/dev/null')\n"
        self.write(".bashrc", STOCK + "__ghostty_hook() { echo hooked; }\n" + hook)
        shell = self.bash()
        shell.after()
        for command in ("true", ". ~/.bashrc", "true"):
            self.assertEqual(plain(shell.after(command)).count("hooked"), 1, command)

    def test_an_environments_name_stays_in_front(self):
        self.write(".bashrc", STOCK + 'PS1="(base) $PS1"\n')
        for prompt, shown in (("chevron", "(base) ~ ❯ "), ("stacked", "\n(base) ~\n❯ ")):
            self.pick(prompt)
            self.assertPrompt(self.bash().after("true"), shown)
        self.write(".bashrc", STOCK + "PS1='mine '$PS1\n")
        self.assertPrompt(self.bash().after(), " ~]$ ")

    def test_failures_that_end_the_shell_or_call_a_trap(self):
        self.write(".bashrc", STOCK + "trap 'echo caught' ERR\n")
        shell = self.bash()
        shell.after()
        self.assertEqual(plain(shell.after("false")).count("caught"), 1)
        shell.after("trap - ERR; set -e")
        self.assertPrompt(shell.after("! true"), "~ ❯ ")
        self.assertPrompt(shell.after("true"), "~ ❯ ")

    def test_unset_names_as_errors(self):
        self.write(".bashrc", STOCK + "set -u\n")
        shell = self.bash(self.repo())
        shell.after()
        said = shell.after("true")
        self.assertPrompt(said, "~/work main ❯ ")
        self.assertNotIn("unbound", said)


class Elsewhere(Bash):
    def test_without_the_script(self):
        shell = self.bash(None, MARS_PREFIX="/nonexistent")
        said = shell.after("(exit 5)\necho code $?")
        self.assertIn("code 5", said)
        self.assertNotIn("No such file", said)
        self.assertPrompt(shell.after("true"), " ~]$ ")

    def test_scripts_and_bash_c_say_nothing_more(self):
        script = self.write("script", "#!/bin/bash\necho hi\n")
        for argv in (["bash", "-c", "echo hi"], ["bash", str(script)], ["sh", "-c", "echo hi"]):
            ran = subprocess.run(argv, capture_output=True, text=True, env=self.env)
            self.assertEqual((ran.stdout, ran.stderr), ("hi\n", ""))

    def test_a_shell_whose_environment_was_reset(self):
        kept = {name: self.env[name] for name in ("HOME", "TERM", "PATH", "LANG")}
        self.env = kept
        self.assertPrompt(self.bash().after(), " ~]$ ")

    def test_root_with_the_environment_kept(self):
        as_root = ["unshare", "--map-root-user"]
        if subprocess.run([*as_root, "true"], capture_output=True).returncode:
            self.skipTest("no user namespaces")
        root_home = self.root / "root"
        root_home.mkdir()
        self.assertPrompt(self.open([*as_root, "bash"], None, HOME=str(root_home)).after(), "]# ")
        self.pick("quiet")
        self.assertPrompt(self.open([*as_root, "bash"]).after(), "~ # ")

    def test_the_line_ghostty_gets(self):
        script = (REPO / "bash/prompt.bash").read_text()
        self.assertIn(f"_mars_prompt_command='{COMMAND}'\n", script)
        if ghostty := shutil.which("ghostty"):
            checked = subprocess.run([ghostty, "+validate-config", f"--config-file={CONF}"],
                                     capture_output=True, text=True)
            self.assertEqual(checked.returncode, 0, checked.stdout)


if __name__ == "__main__":
    unittest.main()
