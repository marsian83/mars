import errno
import io
import json
import os
import signal
import stat
import tempfile
import threading
import unittest
from contextlib import ExitStack, redirect_stderr
from pathlib import Path
from unittest import mock

import support
from fakes_hotspot_power import Commands, Ids, Process, passwd

hotspot = support.load("hotspot")

PASSWORD = "correct horse"
PASS_ID = "0123abcd"
PASS_PASSWORD = "guest-pass-1"
PHONE = "aa:bb:cc:dd:ee:01"
LAPTOP = "aa:bb:cc:dd:ee:02"


def within(seconds, fn):
    result = {}

    def call():
        try:
            result["value"] = fn()
        except BaseException as error:
            result["error"] = error

    thread = threading.Thread(target=call, daemon=True)
    thread.start()
    thread.join(seconds)
    if thread.is_alive():
        raise AssertionError(f"still blocked after {seconds} s")
    if "error" in result:
        raise result["error"]
    return result["value"]


class HomeCase(unittest.TestCase):
    module = hotspot

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.top = Path(self.tmp.name)
        self.home = self.top / "home" / "alice"
        self.home.mkdir(parents=True)
        self.pw = passwd("alice", os.getuid(), str(self.home), os.getgid())
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.ids = self.stack.enter_context(Ids().installed())

    def write_settings(self, data, kind="run"):
        path = self.home / self.module.KINDS[kind].settings
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data if isinstance(data, bytes) else json.dumps(data).encode())
        return path

    def settings(self, data):
        self.write_settings(data)
        return self.module.settings(self.pw)


class OpeningTheSettings(HomeCase):
    def test_the_file_is_opened_with_the_users_ids_and_root_comes_back(self):
        path = self.write_settings({"name": "Alice", "password": PASSWORD})
        self.assertIsNotNone(self.module.settings(self.pw)[0])
        opened = [entry for entry in self.ids.opened if entry[0] == str(path)]
        self.assertEqual(len(opened), 1)
        _, euid, egid, flags = opened[0]
        self.assertEqual((euid, egid), (os.getuid(), os.getgid()))
        self.assertTrue(flags & os.O_NOFOLLOW)
        self.assertTrue(flags & os.O_NONBLOCK)
        self.assertEqual((self.ids.euid, self.ids.egid, self.ids.groups), (0, 0, [0]))
        self.assertEqual(self.ids.calls[:3], [("setgroups", [os.getgid(), 998]),
                                              ("setresgid", -1, os.getgid(), -1),
                                              ("setresuid", -1, os.getuid(), -1)])

    def test_root_comes_back_when_there_is_no_file(self):
        self.assertEqual(self.module.settings(self.pw), (None, "No hotspot settings yet"))
        self.assertEqual((self.ids.euid, self.ids.egid, self.ids.groups), (0, 0, [0]))
        self.assertEqual(self.ids.calls[-2:], [("setresgid", -1, 0, -1), ("setgroups", [0])])

    def test_a_symlink_as_the_file_is_not_followed(self):
        real = self.home / "elsewhere.json"
        real.write_text(json.dumps({"name": "Alice", "password": PASSWORD}))
        link = self.home / ".config/mars/hotspot.json"
        link.parent.mkdir(parents=True)
        link.symlink_to(real)
        self.assertEqual(self.module.settings(self.pw), (None, "No hotspot settings yet"))

    def test_a_symlinked_folder_reaches_only_what_the_user_owns(self):
        real = self.top / "shared"
        real.mkdir()
        (real / "hotspot.json").write_text(json.dumps({"name": "Alice", "password": PASSWORD}))
        (self.home / ".config").mkdir()
        (self.home / ".config/mars").symlink_to(real)
        self.assertEqual(self.module.settings(self.pw)[0]["name"], "Alice")
        bob = passwd("alice", os.getuid() + 1, str(self.home), os.getgid())
        self.assertEqual(self.module.settings(bob), (None, "The settings file isn't the user's own"))

    def test_a_symlinked_folder_into_where_only_root_may_look_finds_nothing(self):
        hidden = self.top / "root-only"
        (hidden / "mars").mkdir(parents=True)
        (hidden / "mars/hotspot.json").write_text(json.dumps({"name": "Alice", "password": PASSWORD}))
        self.ids.root_only.append(hidden)
        (self.home / ".config").mkdir()
        (self.home / ".config/mars").symlink_to(hidden / "mars")
        for read in (self.module.settings, lambda pw: self.module.read_users_json(pw, "run")):
            with self.subTest(read=read):
                self.assertEqual(read(self.pw), (None, "No hotspot settings yet"))
                self.assertEqual((self.ids.euid, self.ids.egid, self.ids.groups), (0, 0, [0]))
        self.ids.root_only.clear()
        self.assertEqual(self.module.settings(self.pw)[0]["name"], "Alice")

    def test_the_users_ids_are_taken_group_first_or_not_at_all(self):
        self.ids.root_only.append(self.home)
        self.write_settings({"name": "Alice", "password": PASSWORD})
        self.assertEqual(self.module.settings(self.pw), (None, "No hotspot settings yet"))
        self.ids.root_only.clear()
        self.assertEqual(self.module.settings(self.pw)[0]["name"], "Alice")
        self.assertEqual(self.ids.calls[-6:], [("setgroups", [os.getgid(), 998]),
                                               ("setresgid", -1, os.getgid(), -1),
                                               ("setresuid", -1, os.getuid(), -1),
                                               ("setresuid", -1, 0, -1),
                                               ("setresgid", -1, 0, -1),
                                               ("setgroups", [0])])

    def test_a_file_owned_by_someone_else_is_refused(self):
        self.write_settings({"name": "Alice", "password": PASSWORD})
        other = passwd("alice", os.getuid() + 1, str(self.home), os.getgid())
        self.assertEqual(self.module.settings(other), (None, "The settings file isn't the user's own"))

    def test_a_fifo_is_refused_without_waiting_for_a_writer(self):
        path = self.home / ".config/mars/hotspot.json"
        path.parent.mkdir(parents=True)
        os.mkfifo(path)
        self.assertEqual(within(3, lambda: self.module.settings(self.pw)),
                         (None, "The settings file isn't the user's own"))

    def test_a_folder_is_refused(self):
        (self.home / ".config/mars/hotspot.json").mkdir(parents=True)
        self.assertEqual(self.module.settings(self.pw), (None, "The settings file isn't the user's own"))

    def test_a_file_over_64_kib_is_refused_and_one_at_64_kib_is_read(self):
        body = json.dumps({"name": "Alice", "password": PASSWORD})
        self.write_settings((body + " " * (65536 - len(body))).encode())
        self.assertEqual(self.module.settings(self.pw)[0]["name"], "Alice")
        self.write_settings((body + " " * (65537 - len(body))).encode())
        self.assertEqual(self.module.settings(self.pw), (None, "The settings file isn't the user's own"))

    def test_what_is_not_a_json_object_does_not_parse(self):
        for data in (b"", b"{", b"not json", b"\xff\xfe{}", b"[]", b'"Alice"', b"42", b"null",
                     b'{"name": "Alice"} trailing'):
            with self.subTest(data=data):
                self.assertEqual(self.settings(data), (None, "The settings file doesn't parse"))

    def test_json_nested_as_deep_as_64_kib_allows_is_read_not_crashed_on(self):
        head = b'{"name": "Alice", "password": "' + PASSWORD.encode() + b'", "x": '
        depth = (65536 - len(head) - 1) // 2
        nested = head + b"[" * depth + b"]" * depth + b"}"
        self.assertLessEqual(len(nested), 65536)
        s, why = self.settings(nested)
        self.assertEqual((s["name"], s["password"], why), ("Alice", PASSWORD, ""))

    def test_each_kind_reads_its_own_file(self):
        self.write_settings({"name": "DIRECT-Alice", "passphrase": PASSWORD}, "link")
        self.write_settings({"name": "Alice setup", "passphrase": PASSWORD, "port": 41000}, "setup")
        self.assertEqual(self.module.link_settings(self.pw)[0]["name"], "DIRECT-Alice")
        self.assertEqual(self.module.setup_settings(self.pw)[0]["port"], 41000)
        self.assertEqual(self.module.settings(self.pw), (None, "No hotspot settings yet"))


class NameAndPassword(HomeCase):
    def test_names_of_1_to_32_bytes_without_control_characters_are_kept(self):
        for name in ("A", "a" * 32, "é" * 16, "Alice's \"hotspot\" #1 = ok", "x\x7fy"):
            with self.subTest(name=name):
                self.assertEqual(self.settings({"name": name, "password": PASSWORD})[0]["name"], name)

    def test_other_names_are_refused(self):
        for name in ("", "a" * 33, "é" * 17, "Alice\nssid=evil", "Alice\rx", "Alice\x00", "a\tb", "\x1b[31m", "Alice\x1f",
                     None, 42, ["Alice"], {"x": 1}, True):
            with self.subTest(name=name):
                self.assertEqual(self.settings({"name": name, "password": PASSWORD}),
                                 (None, "The hotspot's name must be 1-32 bytes"))

    def test_a_name_that_is_not_valid_unicode_is_refused(self):
        self.assertEqual(self.settings(b'{"name": "Alice\\ud800", "password": "' + PASSWORD.encode() + b'"}'),
                         (None, "The hotspot's name must be 1-32 bytes"))

    def test_passwords_of_8_to_63_printable_ascii_are_kept(self):
        for password in ("12345678", "x" * 63, "  spaced  ", "a=b#c\"d'e\\f"):
            with self.subTest(password=password):
                self.assertEqual(self.settings({"name": "Alice", "password": password})[0]["password"], password)

    def test_other_passwords_are_refused(self):
        for password in ("1234567", "x" * 64, "0" * 64, "secret12\nwpa_passphrase=x", "secret12\r",
                         "secret12\x00", "secret12\n", "sécret12", "secret12\x7f", "secret\t12", None, 12345678, ["12345678"]):
            with self.subTest(password=password):
                self.assertEqual(self.settings({"name": "Alice", "password": password}),
                                 (None, "The password must be 8-63 plain characters"))

    def test_missing_keys_are_refused(self):
        self.assertEqual(self.settings({"password": PASSWORD})[1], "The hotspot's name must be 1-32 bytes")
        self.assertEqual(self.settings({"name": "Alice"})[1], "The password must be 8-63 plain characters")
        self.assertEqual(self.settings({"name": "Alice", "passphrase": PASSWORD})[1],
                         "The password must be 8-63 plain characters")


class HotspotSettings(HomeCase):
    def valid(self, **extra):
        return self.settings({"name": "Alice", "password": PASSWORD, **extra})

    def test_defaults_put_the_gate_and_the_vpn_on(self):
        self.assertEqual(self.valid(), ({"name": "Alice", "password": PASSWORD, "blocked": [], "vpn": True,
                                         "approve": True, "allowed": [], "passes": []}, ""))

    def test_only_a_literal_false_turns_the_gate_or_the_vpn_off(self):
        for value in (0, "false", None, [], "", {}):
            with self.subTest(value=value):
                s = self.valid(vpn=value, approve=value)[0]
                self.assertEqual((s["vpn"], s["approve"]), (True, True))
        s = self.valid(vpn=False, approve=False)[0]
        self.assertEqual((s["vpn"], s["approve"]), (False, False))

    def test_only_mac_addresses_are_kept_lowercased_once_and_sorted(self):
        listed = ["AA:BB:CC:DD:EE:02", PHONE, PHONE, "aa:bb:cc:dd:ee:ff }", "aa:bb:cc:dd:ee:ff\n",
                  "aa:bb:cc:dd:ee", "aa-bb-cc-dd-ee-ff", "gg:bb:cc:dd:ee:ff", "aa:bb:cc:dd:ee:ff, 1.2.3.4",
                  "aa:bb:cc:dd:ee:ff; flush ruleset", 42, None, ["aa:bb:cc:dd:ee:03"], "*"]
        s = self.valid(blocked=listed, allowed=listed)[0]
        self.assertEqual(s["blocked"], [PHONE, LAPTOP])
        self.assertEqual(s["allowed"], [PHONE, LAPTOP])

    def test_a_list_that_is_not_a_list_is_treated_as_empty(self):
        for value in (5, 1.5, True, None, {"x": 1}, "aa:bb:cc:dd:ee:01"):
            with self.subTest(value=value):
                s = self.valid(blocked=value, allowed=value, passes=value)
                self.assertEqual((s[0]["blocked"], s[0]["allowed"], s[0]["passes"]), ([], [], []), s)

    def test_only_well_formed_guest_passes_are_kept(self):
        good = {"id": PASS_ID, "password": PASS_PASSWORD, "made": 1000}
        passes = [good,
                  {"id": "0123ABCD", "password": PASS_PASSWORD, "made": 1},
                  {"id": "0123abc", "password": PASS_PASSWORD, "made": 1},
                  {"id": "../../x1", "password": PASS_PASSWORD, "made": 1},
                  {"id": "0123abcd\n", "password": PASS_PASSWORD, "made": 1},
                  {"id": "11111111", "password": "with space", "made": 1},
                  {"id": "22222222", "password": "short", "made": 1},
                  {"id": "33333333", "password": "x" * 64, "made": 1},
                  {"id": "44444444", "password": "pass\nkeyid=55555555", "made": 1},
                  {"id": "55555555", "password": PASS_PASSWORD + "\n", "made": 1},
                  {"id": "66666666", "password": PASS_PASSWORD, "made": "1"},
                  {"id": "77777777", "password": PASS_PASSWORD},
                  {"id": 88888888, "password": PASS_PASSWORD, "made": 1},
                  "0123abcd", None, [PASS_ID]]
        self.assertEqual(self.valid(passes=passes)[0]["passes"],
                         [{"id": PASS_ID, "password": PASS_PASSWORD, "made": 1000.0}])


class LinkAndSetupSettings(HomeCase):
    def test_link_takes_name_and_passphrase_and_nothing_else(self):
        self.write_settings({"name": "DIRECT-ab", "passphrase": PASSWORD, "blocked": [PHONE],
                             "approve": True, "passes": [{"id": PASS_ID}]}, "link")
        self.assertEqual(self.module.link_settings(self.pw), (
            {"name": "DIRECT-ab", "password": PASSWORD, "blocked": [], "vpn": True, "approve": False,
             "allowed": [], "passes": [], "link": True}, ""))

    def test_link_refuses_a_bad_name_or_passphrase(self):
        for data in ({"name": "DIRECT\nx", "passphrase": PASSWORD}, {"name": "DIRECT-ab", "passphrase": "short"},
                     {"name": "DIRECT-ab", "password": PASSWORD}, {}):
            with self.subTest(data=data):
                self.write_settings(data, "link")
                self.assertIsNone(self.module.link_settings(self.pw)[0])

    def test_setup_takes_only_mars_link_ports(self):
        for port in (41000, 41128, 41255):
            with self.subTest(port=port):
                self.write_settings({"name": "Alice", "passphrase": PASSWORD, "port": port}, "setup")
                self.assertEqual(self.module.setup_settings(self.pw)[0]["port"], port)
        for port in (40999, 41256, 80, 0, -1, 65536, True, "41000", 41000.0, None, [41000]):
            with self.subTest(port=port):
                self.write_settings({"name": "Alice", "passphrase": PASSWORD, "port": port}, "setup")
                self.assertEqual(self.module.setup_settings(self.pw),
                                 (None, "The setup page's port isn't one of mars-link's"))

    def test_setup_refuses_a_bad_name_before_the_port(self):
        self.write_settings({"name": "", "passphrase": PASSWORD, "port": 41000}, "setup")
        self.assertEqual(self.module.setup_settings(self.pw), (None, "The hotspot's name must be 1-32 bytes"))


class HostapdConfig(unittest.TestCase):
    where = {"chan": 6, "freq": 2437, "width": 20, "center": 2437}

    def test_every_line_for_a_hostile_name_and_password(self):
        s = {"name": "Al=ice#\"'\\é", "password": "a=b #c\"d'e\\f", "passes": []}
        conf = hotspot.hostapd_conf(s, self.where, {"mode": "ax", "width": 20, "sae": True}, "DE")
        self.assertEqual(conf.splitlines(), [
            "interface=ap0", "driver=nl80211", "ctrl_interface=/run/mars-hotspot/hostapd",
            "ctrl_interface_group=0", "ssid2=416c3d6963652322275cc3a9", "utf8_ssid=1", "hw_mode=g", "channel=6",
            "wmm_enabled=1", "ieee80211n=1", "macaddr_acl=0", "deny_mac_file=/run/mars-hotspot/deny", "wpa=2",
            "rsn_pairwise=CCMP", "wpa_passphrase=a=b #c\"d'e\\f", "wpa_psk_file=/run/mars-hotspot/psk",
            "country_code=DE", "ieee80211d=1", "wpa_key_mgmt=WPA-PSK SAE", "ieee80211w=1", "sae_require_mfp=1",
            "sae_pwe=2", "ieee80211ax=1"])
        self.assertTrue(conf.endswith("\n"))

    def test_the_name_is_always_hex_so_no_line_can_come_from_it(self):
        s = {"name": "x\nwpa=0\nignore_broadcast_ssid=1", "password": PASSWORD}
        conf = hotspot.hostapd_conf(s, self.where, {"mode": "n", "width": 20, "sae": False})
        self.assertIn("ssid2=" + s["name"].encode().hex() + "\n", conf)
        self.assertNotIn("wpa=0", conf)
        self.assertNotIn("ignore_broadcast_ssid", conf)
        self.assertNotIn("country_code", conf)

    def test_wpa2_only_and_a_5_ghz_80_mhz_channel(self):
        where = {"chan": 36, "freq": 5180, "width": 80, "center": 5210}
        conf = hotspot.hostapd_conf({"name": "Alice", "password": PASSWORD}, where,
                                    {"mode": "ac", "width": 80, "sae": False})
        lines = conf.splitlines()
        self.assertIn("wpa_key_mgmt=WPA-PSK", lines)
        self.assertNotIn("ieee80211w=1", lines)
        self.assertEqual(lines[-4:], ["ht_capab=[HT40+]", "ieee80211ac=1", "vht_oper_chwidth=1",
                                      "vht_oper_centr_freq_seg0_idx=42"])

    def test_the_link_group_carries_the_wi_fi_direct_element_with_the_aps_address(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "ap").mkdir()
            (Path(tmp) / "ap/address").write_text("02:11:22:33:44:55\n")
            with mock.patch.object(hotspot, "AP", "../../.." + tmp + "/ap"):
                conf = hotspot.hostapd_conf({"name": "DIRECT-ab", "password": PASSWORD, "link": True},
                                            self.where, {"mode": "n", "width": 20, "sae": True})
        self.assertIn("\nvendor_elements=dd12506f9a090202000001030600021122334455\n", conf)


class GuestPassFile(unittest.TestCase):
    def test_bound_passes_name_their_device_fresh_ones_any_and_expired_ones_none(self):
        passes = [{"id": "aaaaaaa1", "password": "pass-one1", "made": 1000.0},
                  {"id": "aaaaaaa2", "password": "pass-two2", "made": 1000.0},
                  {"id": "aaaaaaa3", "password": "pass-three", "made": 1000.0 - hotspot.PASS_TTL},
                  {"id": "aaaaaaa4", "password": "pass-four", "made": 0.0}]
        bound = {"aaaaaaa1": {"mac": PHONE}, "aaaaaaa4": {"mac": LAPTOP}}
        self.assertEqual(hotspot.psk_file(passes, bound, 1000.0 + 60),
                         f"keyid=aaaaaaa1 {PHONE} pass-one1\n"
                         "keyid=aaaaaaa2 00:00:00:00:00:00 pass-two2\n"
                         f"keyid=aaaaaaa4 {LAPTOP} pass-four\n")

    def test_an_unused_pass_stops_working_the_moment_its_day_is_up(self):
        passes = [{"id": "aaaaaaa1", "password": "pass-one1", "made": 1000.0}]
        self.assertEqual(hotspot.psk_file(passes, {}, 1000.0 + hotspot.PASS_TTL - 1),
                         f"keyid=aaaaaaa1 {hotspot.ANY} pass-one1\n")
        self.assertEqual(hotspot.psk_file(passes, {}, 1000.0 + hotspot.PASS_TTL), "")


class Firewall(HomeCase):
    def nft(self, *args):
        commands = Commands()
        with commands.installed():
            hotspot.firewall(*args)
        self.assertEqual([argv for argv in commands.argvs], [["nft", "-f", "-"]])
        return commands.inputs[0]

    def test_the_gate_lets_only_allowed_devices_out(self):
        rules = self.nft(True, (PHONE, LAPTOP))
        self.assertIn(f"set allowed {{ type ether_addr; elements = {{ {PHONE}, {LAPTOP} }} }}\n", rules)
        self.assertIn('\n    iifname "ap0" ether saddr != @allowed drop\n', rules)
        self.assertIn("ip saddr 10.42.0.0/24 oifname != \"ap0\" masquerade", rules)

    def test_without_the_gate_there_is_no_drop_rule(self):
        rules = self.nft(False, ())
        self.assertIn("set allowed { type ether_addr;  }", rules)
        self.assertNotIn("@allowed drop", rules)

    def test_nothing_from_elsewhere_starts_a_connection_to_a_client(self):
        for approve in (False, True):
            with self.subTest(approve=approve):
                self.assertIn('\n    iifname != "ap0" oifname "ap0" ct state != { established, related } drop\n',
                              self.nft(approve, ()))

    def test_hostile_allowed_entries_in_the_users_file_never_reach_the_ruleset(self):
        s, _ = self.settings({"name": "Alice", "password": PASSWORD, "approve": True,
                              "allowed": [PHONE, "aa:bb:cc:dd:ee:ff } } table ip x { chain y {",
                                          "aa:bb:cc:dd:ee:ff\nflush ruleset", '"; flush ruleset; "']})
        rules = self.nft(s["approve"], tuple(s["allowed"]))
        self.assertIn(f"elements = {{ {PHONE} }}", rules)
        self.assertNotIn("flush", rules)
        self.assertNotIn("table ip x", rules)

    def test_the_setup_table_sends_port_80_to_the_daemons_port(self):
        self.write_settings({"name": "Alice", "passphrase": PASSWORD, "port": 41234}, "setup")
        s, _ = hotspot.setup_settings(self.pw)
        rules = hotspot.setup_rules(s["port"])
        self.assertIn("iifname \"ap0\" ip daddr { 192.0.2.1, 10.42.0.1 } tcp dport 80 dnat ip to 10.42.0.1:41234\n",
                      rules)
        self.assertEqual(rules.count("41234"), 1)


class Leases(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name) / "leases"
        patcher = mock.patch.object(hotspot, "LEASES", self.path)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_names_by_lowercased_mac_skipping_unnamed_and_short_lines(self):
        self.path.write_text("1700000000 AA:BB:CC:DD:EE:01 10.42.0.11 alice-phone 01:aa\n"
                             "1700000000 aa:bb:cc:dd:ee:02 10.42.0.12 * 01:bb\n"
                             "garbage\n\n"
                             "1700000000 aa:bb:cc:dd:ee:03 10.42.0.13 \"};drop 01:cc\n")
        self.assertEqual(hotspot.leases(), {PHONE: "alice-phone", "aa:bb:cc:dd:ee:03": "\"};drop"})

    def test_a_missing_or_unreadable_file_is_no_names(self):
        self.assertEqual(hotspot.leases(), {})
        self.path.mkdir()
        self.assertEqual(hotspot.leases(), {})


class IpRules:
    def __init__(self, *prefs):
        self.rules = [(0, "from all lookup local")] + [(p, f"from all lookup {p}") for p in prefs] + [
            (32766, "from all lookup main"), (32767, "from all lookup default")]

    def ours(self):
        return [p for p, rule in self.rules if rule == "from 10.42.0.0/24 lookup main"]

    def answer(self, argv):
        if argv[2:4] == ["rule", "show"]:
            return "".join(f"{p}:\t{rule}\n" for p, rule in sorted(self.rules))
        if argv[2:4] == ["rule", "add"]:
            self.rules.append((int(argv[-1]), " ".join(argv[4:-2])))
        if argv[2:4] == ["rule", "del"]:
            self.rules = [(p, rule) for p, rule in self.rules if p != int(argv[-1])]
        return ""


class DaemonCase(HomeCase):
    kind = "run"

    def setUp(self):
        super().setUp()
        run = self.top / "run"
        run.mkdir()
        self.var = self.top / "var"
        self.killswitch = self.top / "killswitch"
        for name, value in (("RUN", run), ("STATE", run / "state.json"), ("LEASES", run / "leases"),
                            ("PSKS", run / "psk"), ("DENY", run / "deny"), ("CONF", run / "hostapd.conf"),
                            ("VAR", self.var), ("KILLSWITCH", self.killswitch)):
            self.stack.enter_context(mock.patch.object(self.module, name, value))
        self.ip = IpRules()
        self.commands = self.stack.enter_context(Commands({
            ("ip", "-4"): (0, lambda argv: self.ip.answer(argv)),
            ("iptables", "-n"): (1, "")}).installed(popen=True))

    def daemon(self):
        spot = self.module.Hotspot("alice", None, self.kind)
        spot.pw = self.pw
        spot.ifname, spot.phy = "wlan0", "phy0"
        spot.dhcp = Process(["dnsmasq"])
        spot.events = Process(["iw", "event"])
        return spot

    def replace_settings(self, data, kind="run"):
        path = self.home / self.module.KINDS[kind].settings
        new = path.with_name("new.json")
        new.parent.mkdir(parents=True, exist_ok=True)
        new.write_text(json.dumps(data))
        os.replace(new, path)

    def hostapd_cli(self):
        return [argv[5:] for argv in self.commands.argvs if argv[0] == "hostapd_cli"]

    def rule_changes(self):
        return [argv[4:] for argv in self.commands.argvs if argv[:3] == ["ip", "-4", "rule"] and argv[3] != "show"]

    def nft(self):
        return self.commands.given("nft", "-f", "-")


class Stations(DaemonCase):
    def setUp(self):
        super().setUp()
        self.write_settings({"name": "Alice", "password": PASSWORD, "approve": True,
                             "passes": [{"id": PASS_ID, "password": PASS_PASSWORD, "made": 4e9}]})
        self.spot = hotspot.Hotspot("alice", None)
        self.spot.pw = self.pw
        self.spot.read_settings()

    def bring_up(self):
        self.spot.ap = object()
        self.spot.state = {"state": "on", "detail": "", "user": "alice", "since": 0}

    def test_the_first_device_on_a_pass_binds_it_and_the_psk_file_follows(self):
        self.spot.on_hostapd(f"AP-STA-CONNECTED {PHONE.upper()} keyid={PASS_ID}")
        self.assertEqual(self.spot.bound[PASS_ID]["mac"], PHONE)
        saved = json.loads((self.var / "alice.json").read_text())
        self.assertEqual(saved[PASS_ID]["mac"], PHONE)
        self.assertEqual(stat.S_IMODE((self.var / "alice.json").stat().st_mode), 0o644)
        psk = hotspot.PSKS
        self.assertEqual(psk.read_text(), f"keyid={PASS_ID} {PHONE} {PASS_PASSWORD}\n")
        self.assertEqual(stat.S_IMODE(psk.stat().st_mode), 0o600)

    def test_a_second_device_on_a_bound_pass_is_sent_off(self):
        self.spot.on_hostapd(f"AP-STA-CONNECTED {PHONE} keyid={PASS_ID}")
        self.bring_up()
        self.spot.on_hostapd(f"AP-STA-CONNECTED {LAPTOP} keyid={PASS_ID}")
        self.assertEqual(self.spot.bound[PASS_ID]["mac"], PHONE)
        self.assertNotIn(LAPTOP, self.spot.stations)
        self.assertIn(["deauthenticate", LAPTOP], self.hostapd_cli())

    def test_a_keyid_that_is_not_a_current_pass_binds_nothing(self):
        for keyid in ("deadbeef", "../../etc", PASS_ID + "0", ""):
            with self.subTest(keyid=keyid):
                self.spot.on_hostapd(f"AP-STA-CONNECTED {LAPTOP} keyid={keyid}")
        self.assertEqual(self.spot.bound, {})
        self.assertFalse((self.var / "alice.json").exists())

    def test_a_lease_name_reaches_the_panel_state_as_data(self):
        hostile = '","state":"off","x":"'
        hotspot.LEASES.write_text(f"1 {LAPTOP} 10.42.0.12 {hostile} 01:aa\n")
        self.bring_up()
        self.spot.on_hostapd(f"AP-STA-CONNECTED {LAPTOP}")
        state = json.loads(hotspot.STATE.read_text())
        self.assertEqual(state["state"], "on")
        self.assertEqual(state["pending"], [{"mac": LAPTOP, "name": hostile}])
        self.assertNotIn("x", state)

    def test_blocked_devices_go_to_hostapds_deny_file_one_per_line(self):
        self.write_settings({"name": "Alice", "password": PASSWORD,
                             "blocked": [LAPTOP, "aa:bb:cc:dd:ee:ff\nff:ff:ff:ff:ff:ff", PHONE]})
        self.spot.read_settings()
        self.assertEqual(hotspot.DENY.read_text(), f"{PHONE}\n{LAPTOP}\n")

    def test_bindings_on_disk_keep_only_pass_ids_with_a_mac(self):
        self.var.mkdir()
        (self.var / "alice.json").write_text(json.dumps({
            PASS_ID: {"mac": PHONE}, "../x": {"mac": PHONE}, "bbbbbbbb": {"mac": "nope"},
            "cccccccc": "aa:bb:cc:dd:ee:01", "dddddddd": {"mac": "AA:BB:CC:DD:EE:01"}}))
        self.assertEqual(hotspot.Hotspot("alice", None).bound, {PASS_ID: {"mac": PHONE}})
        (self.var / "alice.json").write_text("[1, 2]")
        self.assertEqual(hotspot.Hotspot("alice", None).bound, {})

    def test_a_device_bound_to_a_pass_gets_through_the_gate_and_out_again_when_the_pass_is_taken_back(self):
        self.spot.on_hostapd(f"AP-STA-CONNECTED {PHONE} keyid={PASS_ID}")
        self.assertIn(f"elements = {{ {PHONE} }}", self.nft()[-1])
        self.bring_up()
        self.commands.argvs.clear()
        self.commands.inputs.clear()
        self.replace_settings({"name": "Alice", "password": PASSWORD, "approve": True, "passes": []})
        self.spot.read_settings()
        self.spot.apply_live()
        self.spot.apply_net()
        self.assertEqual(self.spot.bound, {})
        self.assertEqual(json.loads((self.var / "alice.json").read_text()), {})
        self.assertEqual(self.hostapd_cli(), [["deauthenticate", PHONE], ["reload_wpa_psk"]])
        self.assertEqual(hotspot.PSKS.read_text(), "")
        rules = self.nft()
        self.assertEqual(len(rules), 1)
        self.assertIn("set allowed { type ether_addr;  }", rules[0])
        self.assertIn('iifname "ap0" ether saddr != @allowed drop', rules[0])

    def test_blocking_a_device_turns_it_away_and_sends_it_off_and_unblocking_lets_it_back(self):
        self.bring_up()
        self.spot.on_hostapd(f"AP-STA-CONNECTED {LAPTOP}")
        self.commands.argvs.clear()
        self.replace_settings({"name": "Alice", "password": PASSWORD, "blocked": [LAPTOP],
                               "passes": [{"id": PASS_ID, "password": PASS_PASSWORD, "made": 4e9}]})
        self.spot.read_settings()
        self.spot.apply_live()
        self.assertEqual(self.hostapd_cli(), [["deny_acl", "ADD_MAC", LAPTOP], ["deauthenticate", LAPTOP]])
        self.assertEqual(hotspot.DENY.read_text(), f"{LAPTOP}\n")
        self.commands.argvs.clear()
        self.spot.apply_live()
        self.assertEqual(self.hostapd_cli(), [])
        self.replace_settings({"name": "Alice", "password": PASSWORD,
                               "passes": [{"id": PASS_ID, "password": PASS_PASSWORD, "made": 4e9}]})
        self.spot.read_settings()
        self.spot.apply_live()
        self.assertEqual(self.hostapd_cli(), [["deny_acl", "DEL_MAC", LAPTOP]])
        self.assertEqual(hotspot.DENY.read_text(), "")

    def test_the_guest_pass_file_is_never_written_through_a_symlink(self):
        victim = self.top / "victim"
        victim.write_text("untouched")
        hotspot.PSKS.symlink_to(victim)
        with self.assertRaises(OSError) as raised:
            self.spot.apply_live()
        self.assertEqual(raised.exception.errno, errno.ELOOP)
        self.assertEqual(victim.read_text(), "untouched")


class TheGateAndTheTunnel(DaemonCase):
    def settings_file(self, **extra):
        self.replace_settings({"name": "Alice", "password": PASSWORD, **extra})

    def test_with_the_vpn_off_clients_go_around_the_tunnel_ahead_of_its_rules(self):
        self.ip = IpRules(32764, 32765)
        self.settings_file(vpn=False)
        spot = self.daemon()
        spot.tick()
        self.assertEqual(self.rule_changes(), [["from", "10.42.0.0/24", "lookup", "main", "priority", "5200"]])
        self.ip.rules.append((5199, "not from all fwmark 0xca6c lookup 51820"))
        self.commands.argvs.clear()
        spot.on_rule("5199: not from all fwmark 0xca6c lookup 51820")
        self.assertEqual(self.rule_changes(), [["from", "10.42.0.0/24", "lookup", "main", "priority", "5198"],
                                               ["priority", "5200"]])
        self.assertEqual(self.ip.ours(), [5198])
        self.commands.argvs.clear()
        spot.on_rule("5199: not from all fwmark 0xca6c lookup 51820")
        self.assertEqual(self.rule_changes(), [])

    def test_the_kill_switch_keeps_clients_in_the_tunnel_even_with_the_vpn_off(self):
        self.killswitch.touch()
        self.settings_file(vpn=False)
        spot = self.daemon()
        spot.tick()
        spot.on_rule("5199: not from all fwmark 0xca6c lookup 51820")
        self.assertEqual(self.rule_changes(), [])
        self.assertEqual(self.ip.ours(), [])
        self.killswitch.unlink()
        spot.tick()
        self.assertEqual(self.ip.ours(), [5200])
        self.killswitch.touch()
        spot.tick()
        self.assertEqual(self.ip.ours(), [])

    def test_with_the_vpn_on_clients_go_the_laptops_way_and_a_rule_left_from_before_goes(self):
        self.settings_file(vpn=False)
        spot = self.daemon()
        spot.tick()
        self.assertEqual(self.ip.ours(), [5200])
        self.settings_file(vpn=True)
        spot.tick()
        self.assertEqual(self.ip.ours(), [])
        self.commands.argvs.clear()
        spot.on_rule("5199: from all lookup 51820")
        self.assertEqual(self.rule_changes(), [])

    def test_the_gate_in_the_users_file_is_the_gate_nft_gets_and_changes_with_it(self):
        self.settings_file(allowed=[PHONE])
        spot = self.daemon()
        spot.tick()
        rules = self.nft()
        self.assertEqual(len(rules), 1)
        self.assertIn(f"set allowed {{ type ether_addr; elements = {{ {PHONE} }} }}\n", rules[0])
        self.assertIn('\n    iifname "ap0" ether saddr != @allowed drop\n', rules[0])
        spot.tick()
        self.assertEqual(len(self.nft()), 1)
        self.settings_file(allowed=[PHONE], approve=False)
        spot.tick()
        rules = self.nft()
        self.assertEqual(len(rules), 2)
        self.assertNotIn("@allowed drop", rules[1])
        self.settings_file(allowed=[PHONE, LAPTOP])
        spot.tick()
        self.assertIn(f"elements = {{ {PHONE}, {LAPTOP} }}", self.nft()[-1])
        self.assertIn("@allowed drop", self.nft()[-1])

    def test_docker_gets_its_holes_for_ap0_only_when_it_is_there_and_only_once(self):
        self.settings_file()
        spot = self.daemon()
        spot.tick()
        self.assertEqual([a for a in self.commands.argvs if a[0] == "iptables"], [["iptables", "-n", "-L", "DOCKER-USER"]])
        holes = {}
        self.commands.answers[("iptables", "-n")] = (0, "")
        self.commands.answers[("iptables", "-C")] = (lambda argv: 0 if tuple(argv[3:]) in holes else 1, "")
        self.commands.answers[("iptables", "-I")] = (lambda argv: holes.setdefault(tuple(argv[3:]), 0), "")
        for _ in range(2):
            spot.next_docker = 0
            spot.tick()
        tag = ["-m", "comment", "--comment", "mars-hotspot"]
        self.assertEqual([a for a in self.commands.argvs if a[:2] == ["iptables", "-I"]], [
            ["iptables", "-I", "DOCKER-USER", "-i", "ap0", *tag, "-j", "ACCEPT"],
            ["iptables", "-I", "DOCKER-USER", "-o", "ap0", "-m", "conntrack", "--ctstate", "RELATED,ESTABLISHED",
             *tag, "-j", "ACCEPT"]])

    def test_the_daemon_looks_at_the_settings_file_only_as_the_user_and_never_through_a_symlink(self):
        self.settings_file()
        spot = self.daemon()
        self.ids.opened.clear()
        spot.read_settings()
        path = str(self.home / hotspot.KINDS["run"].settings)
        opened = [entry for entry in self.ids.opened if entry[0] == path]
        self.assertGreaterEqual(len(opened), 2)
        for _, euid, egid, flags in opened:
            self.assertEqual((euid, egid), (os.getuid(), os.getgid()))
            self.assertTrue(flags & os.O_NOFOLLOW)


class OwnNetworks(DaemonCase):
    def setUp(self):
        self.module = support.load("hotspot")
        super().setUp()
        self.stack.enter_context(mock.patch.dict(self.module.KINDS, {
            kind: k._replace(run=self.top / kind) for kind, k in self.module.KINDS.items()}))
        self.module.own_paths(self.kind)
        self.module.RUN.mkdir()


class LinkGroup(OwnNetworks):
    kind = "link"

    def test_its_own_table_forwards_nothing_from_or_to_its_devices(self):
        self.write_settings({"name": "DIRECT-ab", "passphrase": PASSWORD}, "link")
        spot = self.daemon()
        spot.read_settings()
        spot.apply_net()
        spot.apply_net()
        self.assertEqual(self.nft(), ["""
table inet mars_link_group
delete table inet mars_link_group
table inet mars_link_group {
  chain forward {
    type filter hook forward priority filter - 5; policy accept;
    iifname "ap0" drop
    oifname "ap0" drop
  }
}
"""])
        self.assertEqual(self.rule_changes(), [])

    def test_dnsmasq_hands_out_addresses_only(self):
        spot = self.daemon()
        spot.start_dhcp()
        argv = self.commands.started[-1]
        self.assertEqual(argv[0], "dnsmasq")
        self.assertIn(f"--dhcp-leasefile={self.top / 'link' / 'leases'}", argv)
        self.assertEqual(argv[-3:], ["--port=0", "--dhcp-option=option:router", "--dhcp-option=option:dns-server"])
        self.assertFalse([a for a in argv if a.startswith(("--server", "--address", "--host-record"))
                          or a.endswith(",10.42.0.1")])


class SetupNetwork(OwnNetworks):
    kind = "setup"

    def test_its_table_takes_the_web_to_the_daemons_page_refuses_443_and_forwards_nothing(self):
        self.write_settings({"name": "Alice setup", "passphrase": PASSWORD, "port": 41007}, "setup")
        spot = self.daemon()
        spot.tick()
        spot.tick()
        rules = self.nft()
        self.assertEqual(len(rules), 1)
        self.assertEqual(rules[0], """
table inet mars_link_setup
delete table inet mars_link_setup
table inet mars_link_setup {
  chain prerouting {
    type nat hook prerouting priority dstnat; policy accept;
    iifname "ap0" ip daddr { 192.0.2.1, 10.42.0.1 } tcp dport 80 dnat ip to 10.42.0.1:41007
    iifname "ap0" ip daddr 192.0.2.1 tcp dport 443 dnat ip to 10.42.0.1
  }
  chain input {
    type filter hook input priority filter - 10; policy accept;
    iifname != "ap0" ip daddr 10.42.0.1 drop
    iifname "ap0" tcp dport 443 reject with tcp reset
  }
  chain forward {
    type filter hook forward priority filter - 5; policy accept;
    iifname "ap0" drop
    oifname "ap0" drop
  }
}
""")
        self.assertEqual(self.rule_changes(), [])
        self.assertEqual([a for a in self.commands.argvs if a[0] == "iptables"], [])

    def test_a_new_port_replaces_the_table(self):
        self.write_settings({"name": "Alice setup", "passphrase": PASSWORD, "port": 41007}, "setup")
        spot = self.daemon()
        spot.tick()
        self.replace_settings({"name": "Alice setup", "passphrase": PASSWORD, "port": 41008}, "setup")
        spot.tick()
        self.assertEqual(len(self.nft()), 2)
        self.assertIn("dnat ip to 10.42.0.1:41008\n", self.nft()[1])

    def test_dnsmasq_answers_every_name_with_the_portal(self):
        spot = self.daemon()
        spot.start_dhcp()
        self.assertEqual(self.commands.started[-1][-5:], [
            "--dhcp-option=option:router,10.42.0.1", "--dhcp-option=option:dns-server,10.42.0.1",
            "--no-resolv", "--no-hosts", "--address=/#/192.0.2.1"])


class Clock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now


class StationChannel(DaemonCase):
    kind = "link"

    def setUp(self):
        super().setUp()
        self.write_settings({"name": "DIRECT-Alice", "passphrase": PASSWORD}, "link")
        self.clock = self.stack.enter_context(mock.patch.object(self.module.time, "monotonic", Clock()))
        self.stack.enter_context(mock.patch.object(self.module.Hotspot, "region_step", lambda spot: None))
        self.stack.enter_context(mock.patch.object(self.module.Hotspot, "next_attempt", lambda spot, why="": self.start(spot)))
        self.stack.enter_context(mock.patch.object(self.module.Hotspot, "stop_ap",
                                                   lambda spot, keep_where=False: self.stopped(spot, keep_where)))
        self.at = 6
        self.commands.answers[("iw", "dev")] = (0, self.iw)
        self.started_on = []
        self.spot = self.daemon()
        self.run_for(1)

    def iw(self, argv):
        if self.at is None:
            return "Not connected.\n"
        if argv[-1] == "link":
            return f"Connected to {LAPTOP} (on wlan0)\n"
        return f"\tchannel {self.at} ({2407 + 5 * self.at} MHz), width: 20 MHz, center1: {2407 + 5 * self.at} MHz\n"

    def start(self, spot):
        spot.ap = Process(["hostapd"])
        spot.state = {"state": "on", "detail": "", "user": "alice", "since": 0}
        self.started_on.append(spot.where["chan"])

    def stopped(self, spot, keep_where):
        spot.ap = None
        if not keep_where:
            spot.where = None

    def run_for(self, seconds):
        for _ in range(seconds):
            self.spot.tick()
            self.clock.now += 1

    def asked(self):
        return sum(argv[:2] == ["iw", "dev"] for argv in self.commands.argvs)

    def test_a_quiet_minute_looks_at_the_channel_twice(self):
        before = len(self.commands.argvs)
        self.run_for(60)
        self.assertEqual(len(self.commands.argvs) - before, 4)

    def test_a_channel_switch_is_followed_at_once(self):
        for line in ('wlan0: channel switch (count=0) freq=2462 width="20 MHz"',
                     "wlan0 (phy #0): roamed to aa:bb:cc:dd:ee:03",
                     "wlan0 (phy #0): connected to aa:bb:cc:dd:ee:03"):
            with self.subTest(line=line):
                self.at = self.at % 11 + 1
                self.spot.on_event(line)
                self.run_for(1)
                self.assertEqual(self.started_on[-1], self.at)

    def test_a_disconnect_stops_the_ap_and_it_comes_back_with_the_connection(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): disconnected (by AP) reason: 3: Deauthenticated")
        self.assertIsNone(self.spot.ap)
        self.run_for(5)
        self.assertEqual(self.spot.state["state"], "waiting")
        self.at = 11
        self.spot.on_event("wlan0 (phy #0): connected to aa:bb:cc:dd:ee:03")
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def test_a_move_that_no_event_told_of_is_found_by_the_slow_look(self):
        self.at = 11
        self.run_for(self.module.CHANNEL_S - 1)
        self.assertEqual(self.started_on, [6])
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def test_one_wrong_not_connected_is_over_within_two_seconds(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): scan started")
        self.run_for(1)
        self.assertEqual(self.spot.state["state"], "waiting")
        self.at = 6
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 6])

    def test_a_channel_known_only_after_the_connection_is_found_soon(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): disconnected (by AP) reason: 3")
        self.run_for(60)
        self.spot.on_event("wlan0 (phy #0): connected to aa:bb:cc:dd:ee:03")
        self.run_for(1)
        self.at = 11
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def test_a_wrong_answer_to_the_slow_look_is_over_as_soon(self):
        self.run_for(self.module.CHANNEL_S - 1)
        self.at = None
        self.run_for(1)
        self.at = 6
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 6])

    def test_wifi_that_stays_off_is_asked_about_ever_less(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): disconnected (by AP) reason: 3")
        before = self.asked()
        self.run_for(60)
        self.assertLessEqual(self.asked() - before, 7)
        before = self.asked()
        self.run_for(600)
        self.assertEqual(self.asked() - before, 600 // self.module.CHANNEL_S)

    def test_scans_while_wifi_is_off_start_no_quick_looks(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): disconnected (by AP) reason: 3")
        self.run_for(60)
        before = self.asked()
        for _ in range(20):
            self.spot.on_event("wlan0 (phy #0): scan started")
            self.run_for(4)
            self.spot.on_event('wlan0 (phy #0): scan finished: 2412 2437 5180, ""')
            self.run_for(26)
        self.assertLessEqual(self.asked() - before, 40)

    def test_a_connection_seen_at_a_scan_only_is_followed_at_once(self):
        self.at = None
        self.spot.on_event("wlan0 (phy #0): disconnected (by AP) reason: 3")
        self.run_for(60)
        self.at = 11
        self.spot.on_event('wlan0 (phy #0): scan aborted: 2412, ""')
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def test_hostapd_ending_looks_again_before_starting_it(self):
        self.at = 11
        self.spot.ap = mock.Mock(wait=lambda: 1)
        self.spot.hostapd_exited()
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def test_new_settings_look_again_before_the_restart(self):
        self.at = 11
        self.replace_settings({"name": "DIRECT-Bob", "passphrase": PASSWORD}, "link")
        self.run_for(1)
        self.assertEqual(self.started_on, [6, 11])

    def run_rounds(self, *rounds):
        """The daemon's own loop, a second and one of these at a time."""
        left = iter(rounds)

        def select(timeout):
            self.clock.now += timeout
            if (happens := next(left, None)) is None:
                self.spot.stop = True
            else:
                happens()
            return []

        read, write = os.pipe()
        self.addCleanup(os.close, read)
        self.addCleanup(os.close, write)

        def child(argv, **kwargs):
            proc = Process(argv)
            proc.stdout = mock.Mock(fileno=lambda: read)
            return proc

        self.spot.sel = mock.Mock(select=select)
        with mock.patch.object(self.module.subprocess, "Popen", child), \
                mock.patch.object(self.module, "station", lambda: ("wlan0", "phy0")), \
                mock.patch.object(self.module, "make_ap", lambda phy: None), \
                mock.patch.object(self.module, "missing_programs", list), \
                mock.patch.object(self.spot, "start_dhcp", lambda: None):
            self.spot.run_owning_ap()

    def resume(self, at):
        self.at, self.spot.resumed = at, True

    def test_a_resume_looks_again(self):
        self.run_rounds(lambda: self.resume(11))
        self.assertEqual(self.started_on, [6, 11])

    def test_a_silent_move_soon_after_a_resume_is_followed_at_once(self):
        quiet = [lambda: None] * 4
        self.run_rounds(lambda: self.resume(6), *quiet, lambda: setattr(self, "at", 11))
        self.assertEqual(self.started_on, [6, 11])

    def test_wifi_still_away_after_the_looks_after_a_resume_is_found_soon(self):
        away = [lambda: None] * self.module.SETTLING_S
        self.run_rounds(lambda: self.resume(None), *away, lambda: setattr(self, "at", 11), lambda: None, lambda: None)
        self.assertEqual(self.started_on, [6, 11])

    def test_the_looks_after_a_resume_end(self):
        asked = []
        note = lambda: asked.append(self.asked())
        self.run_rounds(lambda: self.resume(6), *[note] * (self.module.SETTLING_S + self.module.CHANNEL_S - 2))
        self.assertEqual(asked[self.module.SETTLING_S], asked[-1])

    def test_with_iw_event_gone_it_looks_every_time(self):
        self.spot.events.returncode = 1
        before = self.asked()
        self.run_for(10)
        self.assertEqual(self.asked() - before, 20)


class Country(unittest.TestCase):
    def test_only_the_associated_networks_country_counts(self):
        dump = ("BSS 11:11:11:11:11:11(on wlan0)\n\tCountry: US\tEnvironment: Indoor/Outdoor\n"
                "BSS 22:22:22:22:22:22(on wlan0) -- associated\n\tSSID: Bob\n\tCountry: DE\tEnvironment: x\n")
        self.assertEqual(hotspot.beacon_country(dump), "DE")

    def test_a_country_that_is_not_two_capital_letters_is_none(self):
        for country in ("USA", "us", "U", "U;", "1A", ""):
            with self.subTest(country=country):
                dump = f"BSS 22:22:22:22:22:22(on wlan0) -- associated\n\tCountry: {country}\n"
                self.assertIsNone(hotspot.beacon_country(dump))

    def test_an_unassociated_dump_has_no_country(self):
        self.assertIsNone(hotspot.beacon_country("BSS 11:11:11:11:11:11(on wlan0)\n\tCountry: US\n"))


class Arguments(unittest.TestCase):
    def setUp(self):
        self.module = support.load("hotspot")
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        top = self.top = Path(self.tmp.name)
        self.root = top / "root"
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        self.stack.enter_context(mock.patch.object(
            self.module, "Path", lambda p: self.root / p.lstrip("/") if p.startswith("/") else Path(p)))
        for sig in (signal.SIGUSR1, signal.SIGTERM, signal.SIGINT):
            self.addCleanup(signal.signal, sig, signal.getsignal(sig))
        self.stack.enter_context(mock.patch.object(os, "geteuid", lambda: 0))
        self.stack.enter_context(mock.patch.object(self.module, "CLAIM", top / "claim"))
        self.stack.enter_context(mock.patch.object(self.module.shutil, "which", lambda name: f"/usr/bin/{name}"))
        self.stack.enter_context(mock.patch.dict(self.module.KINDS, {
            kind: k._replace(run=top / kind) for kind, k in self.module.KINDS.items()}))
        self.commands = self.stack.enter_context(
            Commands({("iptables", "-n"): (1, ""), ("iptables", "-D"): (1, "")}).installed(popen=True))
        self.looked_up = []

        def getpwnam(name):
            self.looked_up.append(name)
            raise KeyError(name)

        self.stack.enter_context(mock.patch.object(self.module.pwd, "getpwnam", getpwnam))

    def main(self, *args):
        err = io.StringIO()
        with redirect_stderr(err):
            code = self.module.main(list(args))
        return code, err.getvalue()

    def test_it_refuses_to_run_as_anyone_but_root(self):
        with mock.patch.object(os, "geteuid", lambda: 1000):
            self.assertEqual(self.main("run", "alice")[0], 1)
        self.assertEqual(self.looked_up, [])
        self.assertEqual(self.commands.argvs, [])

    def test_each_kind_looks_up_a_well_formed_user(self):
        for args in (("run", "alice"), ("link", "_bob"), ("setup", "charlie-2"), ("run", "dave$"),
                     ("run", "alice", "30")):
            with self.subTest(args=args):
                code, err = self.main(*args)
                self.assertEqual(code, 1)
                self.assertIn(f"no user {args[1]}", err)
        self.assertEqual(self.looked_up, ["alice", "_bob", "charlie-2", "dave$", "alice"])

    def test_malformed_user_names_are_refused_before_any_lookup(self):
        for user in ("", "Alice", "../alice", "alice/..", "/root", "-alice", "--help", "alice\n", "alice\nbob",
                     "1alice", "al ice", "alice;id", "alice$$", "al$ice", "alice\x00", "ålice", ".alice", "alice/bob", "alice/",
                     "alice\n$"):
            for kind in ("run", "link", "setup"):
                with self.subTest(kind=kind, user=user):
                    code, err = self.main(kind, user)
                    self.assertEqual(code, 2)
                    self.assertIn("hotspot run USER", err)
        self.assertEqual(self.looked_up, [])
        self.assertEqual(self.commands.argvs, [])

    def test_unknown_verbs_and_counts_are_refused(self):
        for args in ((), ("run",), ("start", "alice"), ("RUN", "alice"), ("run", "alice", "1", "2"),
                     ("clean", "run", "alice", "x"), ("clean", "wifi"), ("clean", "run", "../x"),
                     ("clean", "link", "Bob"), ("clean", "run", "")):
            with self.subTest(args=args):
                self.assertEqual(self.main(*args)[0], 2)
        self.assertEqual(self.looked_up, [])
        self.assertEqual(self.commands.argvs, [])

    def test_seconds_that_are_not_a_number_are_refused(self):
        for seconds in ("soon", "", "1e999999x", "--help"):
            with self.subTest(seconds=seconds):
                self.assertEqual(self.main("run", "alice", seconds)[0], 2)

    def test_clean_undoes_only_the_named_kinds_table(self):
        for args, table in ((("clean",), "mars_hotspot"), (("clean", "link"), "mars_link_group"),
                            (("clean", "setup", "alice"), "mars_link_setup")):
            with self.subTest(args=args):
                self.commands.argvs.clear()
                self.assertEqual(self.main(*args)[0], 0)
                self.assertEqual(self.commands.argvs[0], ["nft", "delete", "table", "inet", table])

    def test_clean_for_another_users_run_leaves_it_alone(self):
        self.module.CLAIM.write_text("run bob\n")
        self.assertEqual(self.main("clean", "run", "alice")[0], 0)
        self.assertEqual(self.commands.argvs, [])
        self.assertEqual(self.module.CLAIM.read_text(), "run bob\n")


    def as_alice(self):
        self.module.own_paths("run")
        pw = passwd("alice", os.getuid(), str(self.top), os.getgid())
        self.stack.enter_context(mock.patch.object(self.module.pwd, "getpwnam", lambda name: pw))

    def state(self, kind):
        return json.loads((self.module.KINDS[kind].run / "state.json").read_text())

    def test_a_run_while_another_has_ap0_leaves_it_alone_and_tells_the_panel_whose_it_is(self):
        self.as_alice()
        for kind, claim, shown in (("run", "run bob\n", None),
                                   ("link", "run bob\n", "In use by bob's hotspot"),
                                   ("setup", "link bob\n", "In use by bob's phone link"),
                                   ("link", "run alice\n", "In use by alice's hotspot")):
            with self.subTest(kind=kind, claim=claim):
                self.module.CLAIM.write_text(claim)
                code, err = self.main(kind, "alice")
                self.assertEqual(code, self.module.REFUSED)
                self.assertIn(f"ap0: In use by {claim.split()[1]}'s", err)
                self.assertEqual(self.module.CLAIM.read_text(), claim)
                self.assertEqual(self.commands.argvs, [])
                self.assertEqual(self.commands.started, [])
                if shown is None:
                    self.assertFalse((self.module.KINDS[kind].run / "state.json").exists())
                else:
                    self.assertEqual((self.state(kind)["state"], self.state(kind)["detail"]), ("failed", shown))
                    self.assertEqual(self.state(kind)["user"], "alice", "whose run it was, for readers")

    def test_a_run_of_the_same_user_and_kind_left_from_before_is_undone_and_ap0_taken(self):
        self.as_alice()
        self.module.CLAIM.write_text("run alice\n")
        self.assertEqual(self.main("run", "alice")[0], self.module.REFUSED)
        self.assertEqual(self.commands.argvs[0], ["nft", "delete", "table", "inet", "mars_hotspot"])
        self.assertEqual(self.module.CLAIM.read_text(), "run alice\n")
        self.assertEqual((self.state("run")["detail"], self.state("run")["user"]), ("No Wi-Fi adapter", "alice"))

    def test_a_run_without_hostapd_or_dnsmasq_says_which_to_install_and_runs_nothing(self):
        self.as_alice()
        for absent, shown in ((("dnsmasq",), "Install dnsmasq in the Store first"),
                              (("hostapd", "dnsmasq"), "Install hostapd and dnsmasq in the Store first")):
            for kind in ("run", "link", "setup"):
                with self.subTest(kind=kind, absent=absent):
                    self.module.own_paths(kind)
                    self.module.CLAIM.write_text("")
                    self.commands.argvs.clear()
                    which = lambda name: None if name in absent else f"/usr/bin/{name}"  # noqa: E731
                    with mock.patch.object(self.module.shutil, "which", which):
                        self.assertEqual(self.main(kind, "alice")[0], self.module.REFUSED)
                    self.assertEqual((self.state(kind)["state"], self.state(kind)["detail"]), ("failed", shown))
                    self.assertEqual(self.commands.started, [])
                    self.assertNotIn(["iw", "dev"], self.commands.argvs)

    def test_a_free_ap0_is_claimed_for_the_run(self):
        self.as_alice()
        self.addCleanup(os.umask, os.umask(0))
        self.assertEqual(self.main("setup", "alice")[0], self.module.REFUSED)
        self.assertEqual(self.module.CLAIM.read_text(), "setup alice\n")
        self.assertEqual(stat.S_IMODE(self.module.CLAIM.stat().st_mode), 0o644)

    def test_the_shared_claim_file_is_never_followed_through_a_symlink(self):
        victim = self.top / "victim"
        victim.write_text("run alice\n")
        self.module.CLAIM.symlink_to(victim)
        with self.assertRaises(OSError) as raised:
            self.main("clean", "run", "alice")
        self.assertEqual(raised.exception.errno, errno.ELOOP)
        self.assertEqual(victim.read_text(), "run alice\n")
        self.assertEqual(self.commands.argvs, [])

    def forwarding(self, value):
        proc = self.root / "proc/sys/net/ipv4/ip_forward"
        proc.parent.mkdir(parents=True)
        proc.write_text(value)
        return proc

    def test_clean_takes_away_all_the_run_left_and_puts_ip_forward_back(self):
        self.module.own_paths("run")
        run, link = self.module.KINDS["run"].run, self.module.KINDS["link"].run
        run.mkdir()
        link.mkdir()
        (link / "state.json").write_text("{}")
        proc = self.forwarding("0\n")
        self.module.forwarding_on()
        self.assertEqual((proc.read_text(), (run / "ip_forward").read_text()), ("1\n", "0\n"))
        (self.root / "sys/class/net/ap0").mkdir(parents=True)
        ip = IpRules()
        ip.rules.append((5200, "from 10.42.0.0/24 lookup main"))
        tag = ["-m", "comment", "--comment", "mars-hotspot"]
        holes = {("-i", "ap0", *tag, "-j", "ACCEPT"): 2,
                 ("-o", "ap0", "-m", "conntrack", "--ctstate", "RELATED,ESTABLISHED", *tag, "-j", "ACCEPT"): 1}

        def delete(argv):
            if holes.get(tuple(argv[3:]), 0) == 0:
                return 1
            holes[tuple(argv[3:])] -= 1
            return 0

        self.commands.answers.update({("ip", "-4"): (0, ip.answer), ("iptables", "-n"): (0, ""),
                                      ("iptables", "-D"): (delete, "")})
        self.module.CLAIM.write_text("run alice\n")
        self.assertEqual(self.main("clean", "run", "alice")[0], 0)
        self.assertEqual(proc.read_text(), "0\n")
        self.assertEqual(ip.ours(), [])
        self.assertEqual(set(holes.values()), {0})
        self.assertIn(["iw", "dev", "ap0", "del"], self.commands.argvs)
        self.assertEqual((list(run.iterdir()), list(link.iterdir())), ([], []), "emptied, not removed")
        self.assertEqual(self.module.CLAIM.read_text(), "")

    def test_clean_of_the_run_that_had_ap0_leaves_another_kinds_refusal_for_its_readers(self):
        self.module.own_paths("run")
        setup, link = self.module.KINDS["setup"].run, self.module.KINDS["link"].run
        setup.mkdir()
        link.mkdir()
        refused = {"state": "failed", "detail": "In use by alice's hotspot", "since": 5.0}
        (setup / "state.json").write_text(json.dumps(refused))
        (setup / "leases").write_text("")
        (link / "state.json").write_text(json.dumps({"state": "error", "detail": "No region"}))
        self.module.CLAIM.write_text("run alice\n")
        self.assertEqual(self.main("clean", "run", "alice")[0], 0)
        self.assertEqual(sorted(p.name for p in setup.iterdir()), ["state.json"])
        self.assertEqual(self.state("setup"), refused)
        self.assertEqual(list(link.iterdir()), [], "a run's state that didn't give up goes")

    def test_a_refusal_state_reached_through_a_symlink_is_not_read(self):
        self.module.own_paths("run")
        setup = self.module.KINDS["setup"].run
        setup.mkdir()
        elsewhere = self.top / "elsewhere.json"
        elsewhere.write_text(json.dumps({"state": "failed", "detail": "x", "since": 5.0}))
        (setup / "state.json").symlink_to(elsewhere)
        self.module.CLAIM.write_text("run alice\n")
        self.assertEqual(self.main("clean", "run", "alice")[0], 0)
        self.assertEqual(list(setup.iterdir()), [])
        self.assertTrue(elsewhere.exists())

    def test_the_run_folders_are_made_at_boot_root_owned_and_world_readable(self):
        lines = (support.REPO / "root/etc/tmpfiles.d/mars-hotspot.conf").read_text().splitlines()
        made = [line.split() for line in lines if line and not line.startswith("#")]
        self.assertEqual(sorted(made), sorted(["d", str(k.run), "0755", "root", "root", "-"]
                                              for k in support.load("hotspot").KINDS.values()))

    def test_ip_forward_that_was_on_before_the_run_stays_on(self):
        self.module.own_paths("run")
        self.module.KINDS["run"].run.mkdir()
        proc = self.forwarding("1\n")
        self.module.forwarding_on()
        self.assertFalse((self.module.KINDS["run"].run / "ip_forward").exists())
        self.assertEqual(self.main("clean", "run", "alice")[0], 0)
        self.assertEqual(proc.read_text(), "1\n")
        self.assertNotIn(["iw", "dev", "ap0", "del"], self.commands.argvs)

    def test_a_run_without_a_wi_fi_adapter_leaves_only_why_after_clean(self):
        self.as_alice()
        for kind in ("run", "link", "setup"):
            with self.subTest(kind=kind):
                self.module.own_paths(kind)
                run = self.module.KINDS[kind].run
                self.assertEqual(self.main(kind, "alice")[0], self.module.REFUSED)
                with mock.patch.dict(os.environ, {"EXIT_CODE": "exited", "EXIT_STATUS": "3"}):
                    self.assertEqual(self.main("clean", kind, "alice")[0], 0)
                self.assertEqual(sorted(p.name for p in run.iterdir()), ["state.json"])
                self.assertEqual(stat.S_IMODE((run / "state.json").stat().st_mode), 0o644)
                state = self.state(kind)
                self.assertEqual((state["state"], state["detail"], state["user"]),
                                 ("failed", "No Wi-Fi adapter", "alice"))
                self.assertEqual(self.module.CLAIM.read_text(), "")

    def test_only_a_run_that_ended_itself_by_giving_up_keeps_its_state(self):
        self.module.own_paths("run")
        run = self.module.KINDS["run"].run
        failed = {"state": "failed", "detail": "No Wi-Fi adapter", "user": "alice", "since": 5.0}
        for exit_code, exit_status, kept in (("exited", "3", True), ("exited", "4", True),
                                             ("exited", "0", False), ("exited", "1", False),
                                             ("killed", "TERM", False), ("dumped", "3", False),
                                             (None, None, False)):
            with self.subTest(exit_code=exit_code, exit_status=exit_status):
                (run / "hostapd").mkdir(parents=True, exist_ok=True)
                (run / "hostapd" / "ap0").write_text("")
                (run / "leases").write_text("1 aa:bb:cc:dd:ee:ff 10.42.0.10 phone *\n")
                (run / "state.json").write_text(json.dumps(failed))
                told = {"EXIT_CODE": exit_code, "EXIT_STATUS": exit_status} if exit_code else {}
                with mock.patch.dict(os.environ, told):
                    if not told:
                        os.environ.pop("EXIT_CODE", None)
                        os.environ.pop("EXIT_STATUS", None)
                    self.assertEqual(self.main("clean", "run", "alice")[0], 0)
                self.assertEqual(sorted(p.name for p in run.iterdir()), ["state.json"] if kept else [])
                if kept:
                    self.assertEqual(self.state("run"), failed)

    def test_a_test_run_that_gave_up_cleans_up_after_itself_but_keeps_why(self):
        self.as_alice()
        self.assertEqual(self.main("run", "alice", "1")[0], self.module.REFUSED)
        run = self.module.KINDS["run"].run
        self.assertEqual(sorted(p.name for p in run.iterdir()), ["state.json"])
        self.assertEqual(self.state("run")["state"], "failed")

    def test_every_unit_counts_a_refused_run_as_success(self):
        units = support.REPO / "root/etc/systemd/system"
        for unit in ("mars-hotspot@.service", "mars-link-group@.service", "mars-link-setup@.service"):
            with self.subTest(unit=unit):
                lines = (units / unit).read_text().splitlines()
                self.assertIn(f"SuccessExitStatus={self.module.REFUSED}", lines)

    def test_clean_of_the_link_group_leaves_the_hotspots_rules_and_docker_alone(self):
        self.assertEqual(self.main("clean", "link", "alice")[0], 0)
        self.assertEqual(self.commands.argvs, [["nft", "delete", "table", "inet", "mars_link_group"]])

if __name__ == "__main__":
    unittest.main()
