import json
import shutil
import subprocess
import unittest

import support

RULE = support.REPO / "root/etc/polkit-1/rules.d/50-mars-accounts.rules"
RUNNER = """
const [rule, questions] = JSON.parse(require("fs").readFileSync(0, "utf8"));
const rules = [];
const polkit = {Result: {YES: "yes", AUTH_ADMIN: "auth_admin", NOT_HANDLED: null}, addRule: f => rules.push(f)};
new Function("polkit", rule)(polkit);
const answers = questions.map(([id, who]) => rules[0]({id}, {...who, isInGroup: g => who.groups.includes(g)}));
console.log(JSON.stringify(answers));
"""
CALLERS = [{"local": local, "active": active, "groups": groups}
           for local in (True, False) for active in (True, False) for groups in ([], ["wheel"])]


@unittest.skipUnless(shutil.which("node"), "needs node to run polkit's JavaScript")
class AccountsRule(unittest.TestCase):
    def answers(self, action):
        asked = json.dumps([RULE.read_text(), [(action, who) for who in CALLERS]])
        ran = subprocess.run(["node", "-e", RUNNER], input=asked, capture_output=True, text=True,
                             check=True, timeout=30)
        return set(json.loads(ran.stdout))

    def test_changing_someone_elses_account_asks_everyone_each_time(self):
        self.assertEqual(self.answers("org.freedesktop.accounts.user-administration"), {"auth_admin"})

    def test_your_own_account_and_other_programs_are_left_alone(self):
        for action in ("org.freedesktop.accounts.change-own-user-data", "org.freedesktop.accounts.change-own-password",
                       "org.freedesktop.accounts.user-administrationx", "com.marslinux.people.add"):
            with self.subTest(action=action):
                self.assertEqual(self.answers(action), {None})


if __name__ == "__main__":
    unittest.main()
