import base64
import contextlib
import fcntl
import io
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path
from unittest import mock

import support
from fakes_hotspot_power import Commands

secureboot = support.load("secureboot")

OWN_CERTIFICATE = bytes(range(48, 112))
VENDOR_CERTIFICATE = bytes(range(112, 176))
DB_CERTIFICATE = bytes(range(176, 240))
ATTRIBUTES = b"\x27\x00\x00\x00"
VOLATILE = b"\x06\x00\x00\x00"
WIN_CERT_REVISION_2_0 = 0x0200
WIN_CERT_TYPE_PKCS_SIGNED_DATA = 0x0002
PKCS7_SIGNED_DATA_HEAD = bytes.fromhex("3082ffff06092a864886f70d010702a082")
THIS_BOOT = "0f6e3c1a-0000-4000-8000-000000000001"
LAST_BOOT = "0f6e3c1a-0000-4000-8000-000000000002"


def pem(der: bytes) -> str:
    body = base64.b64encode(der).decode("ascii")
    return f"{secureboot.CERTIFICATE_BEGIN}\n{body}\n{secureboot.CERTIFICATE_END}\n"


def signature_list(der: bytes) -> bytes:
    return ATTRIBUTES + b"\x00" * 28 + b"\x11" * 16 + der


def is_signed(path) -> bool:
    return secureboot.signed_by(str(path), DB_CERTIFICATE)


def security_directory(image: bytes) -> int:
    optional = int.from_bytes(image[60:64], "little") + 24
    magic = int.from_bytes(image[optional:optional + 2], "little")
    return optional + {0x10B: 96, 0x20B: 112}[magic] + 4 * 8


def pe(signature_bytes: int, sections: tuple[bytes, ...] = (), magic: int = 0x20B) -> bytes:
    """A PE32+ (or, by magic, PE32) header whose certificate table (data directory 4) is
    signature_bytes long, followed by a section table naming sections and some code."""
    header = 64
    optional = header + 24
    optional_size = {0x10B: 96, 0x20B: 112}[magic] + 16 * 8
    table = optional + optional_size
    image = bytearray(table + 40 * len(sections) + 64)
    image[:2] = b"MZ"
    image[60:64] = header.to_bytes(4, "little")
    image[header:header + 4] = b"PE\0\0"
    image[header + 6:header + 8] = len(sections).to_bytes(2, "little")
    image[header + 20:header + 22] = optional_size.to_bytes(2, "little")
    image[optional:optional + 2] = magic.to_bytes(2, "little")
    security = security_directory(image)
    image[security:security + 4] = (len(image) - 8).to_bytes(4, "little")
    image[security + 4:security + 8] = signature_bytes.to_bytes(4, "little")
    for number, name in enumerate(sections):
        image[table + 40 * number:table + 40 * number + len(name)] = name
    image[-64:] = b"\x90" * 64
    return bytes(image)


def signed_pe(unsigned: bytes, der: bytes) -> bytes:
    """unsigned with a certificate table appended as sbctl appends it: one WIN_CERTIFICATE
    holding PKCS#7 SignedData whose certificates include der, padded to 8 bytes."""
    signed_data = PKCS7_SIGNED_DATA_HEAD + b"\x31\x0f" + bytes(15) + der + bytes(40)
    length = 8 + len(signed_data)
    certificate = (length.to_bytes(4, "little") + WIN_CERT_REVISION_2_0.to_bytes(2, "little")
                   + WIN_CERT_TYPE_PKCS_SIGNED_DATA.to_bytes(2, "little") + signed_data)
    certificate += bytes(-len(certificate) % 8)
    image = bytearray(unsigned)
    security = security_directory(image)
    image[security:security + 4] = len(unsigned).to_bytes(4, "little")
    image[security + 4:security + 8] = len(certificate).to_bytes(4, "little")
    return bytes(image) + certificate


UNSIGNED = pe(0)
SYSTEMD_BOOT = pe(0, (b".text", b".sdmagic", b".data"))


class SecureBootCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.efivars = root / "efivars"
        self.efivars.mkdir()
        self.sbctl_dir = root / "sbctl"
        self.sbctl_dir.mkdir()
        self.keys = self.sbctl_dir / "keys"
        self.files_db = self.sbctl_dir / "files.json"
        self.sbctl_conf = root / "sbctl.conf"
        self.esp = root / "efi"
        self.undo_images = root / "mars-boot/images"
        self.mars_undo = root / "usr/lib/mars-undo/mars-undo"
        self.mars_undo.parent.mkdir(parents=True)
        self.mars_undo.write_text("")
        self.image = self.esp / "EFI/mars/mars.efi"
        self.loaders = (self.esp / "EFI/systemd/systemd-bootx64.efi",
                        self.esp / "EFI/BOOT/BOOTX64.EFI")
        self.systemd_boot = root / "usr/lib/systemd/boot/efi/systemd-bootx64.efi"
        self.signed_copy = Path(f"{self.systemd_boot}.signed")
        self.fwupd = root / "usr/lib/fwupd/efi/fwupdx64.efi"
        self.fwupd_signed = Path(f"{self.fwupd}.signed")
        for path in (self.image, *self.loaders, self.systemd_boot):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(self.unsigned_bytes(path))
        self.boot_id = root / "boot_id"
        self.boot_id.write_text(THIS_BOOT + "\n")
        self.enrolled_in = root / "mars-secureboot/enrolled"
        self.enrolled_in.parent.mkdir()
        self.lock = root / "lock"
        self.pacman_lock = root / "pacman/db.lck"
        self.pacman_lock.parent.mkdir()
        self.own_pidfd = os.pidfd_open(os.getpid())
        self.addCleanup(os.close, self.own_pidfd)
        for name, value in (("EFIVARS", str(self.efivars)),
                            ("SBCTL_DIR", str(self.sbctl_dir)),
                            ("SBCTL_CONF", str(self.sbctl_conf)),
                            ("SBCTL_OLD_DIR", str(root / "secureboot")),
                            ("ESP", str(self.esp)),
                            ("BOOT", str(self.esp)),
                            ("IMAGE", str(self.image)),
                            ("UNDO_IMAGES", str(self.undo_images)),
                            ("MARS_UNDO", str(self.mars_undo)),
                            ("UNDO_POINTS", str(root / "mars-boot/points")),
                            ("SNAPSHOTS", str(root / "snapshots")),
                            ("LOADER", str(self.loaders[0])),
                            ("FALLBACK", str(self.loaders[1])),
                            ("SYSTEMD_BOOT", str(self.systemd_boot)),
                            ("FWUPD_LOADER", str(self.fwupd)),
                            ("ENROLLED_IN", str(self.enrolled_in)),
                            ("BOOT_ID", str(self.boot_id)),
                            ("LOCK", str(self.lock)),
                            ("PACMAN_LOCK", str(self.pacman_lock)),
                            ("time", types.SimpleNamespace(monotonic=lambda: self.now))):
            patcher = mock.patch.object(secureboot, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        which = mock.patch.object(shutil, "which", lambda name: f"/usr/bin/{name}")
        which.start()
        self.addCleanup(which.stop)
        self.now = 1000.0
        self.authorized = True
        self.asks = []
        self.during_ask = None
        self.enrol_code = 0
        self.enrol_words = ""
        self.enrol_takes = 0
        self.sign_code = 0
        self.wont_sign = set()
        self.undo_code = 0
        self.undo_words = ""
        self.create_code = 0
        self.create_words = ""
        self.timeouts = []
        self.commands = Commands({
            ("sbctl", "sign"): (self.signing, ""),
            (str(self.mars_undo), "sign-images"): (self.undo_signing, lambda argv: self.undo_words),
            ("sbctl", "enroll-keys"): (self.enrolling, lambda argv: self.enrol_words),
            ("sbctl", "create-keys"): (self.creating, lambda argv: self.create_words),
            ("pkcheck", "--action-id"): (lambda argv: 0 if self.authorized else 3, ""),
        })
        installed = self.commands.installed(answered=True)
        installed.__enter__()
        self.addCleanup(installed.__exit__, None, None, None)
        whole = mock.patch.object(secureboot, "run_whole", self.run_whole)
        whole.start()
        self.addCleanup(whole.stop)
        self.addCleanup(self.never_verified_nor_saved_through_sbctl)

        def timed(argv, *args, timeout=None, **kwargs):
            self.timeouts.append((argv[1], timeout))
            return self.commands.run(argv, *args, **kwargs)
        run = mock.patch.object(subprocess, "run", timed)
        run.start()
        self.addCleanup(run.stop)
        real_authorized = secureboot.authorized

        def asking(action, caller, **kwargs):
            self.asks.append(kwargs)
            if self.during_ask:
                self.during_ask()
            return real_authorized(action, caller, **kwargs)
        asked = mock.patch.object(secureboot, "authorized", asking)
        asked.start()
        self.addCleanup(asked.stop)

    def all_boot_files(self):
        return [self.signed_copy, self.image, *self.loaders]

    def unsigned_bytes(self, path) -> bytes:
        return SYSTEMD_BOOT if path == self.loaders[1] else UNSIGNED

    def never_verified_nor_saved_through_sbctl(self):
        """sbctl verify can't read past the ESP under landlock, and sign -s saves nothing for a
        file our key signed already: the helper does both itself."""
        for run in self.sbctl_runs():
            self.assertNotEqual(run[0], "verify", run)
            self.assertNotIn("-s", run, run)

    def signing(self, argv):
        """sbctl sign -o OUTPUT FILE: FILE signed with the db key, to OUTPUT."""
        source, output = argv[-1], argv[argv.index("-o") + 1]
        if source in self.wont_sign:
            return 1
        if self.sign_code == 0:
            Path(output).write_bytes(signed_pe(Path(source).read_bytes(), DB_CERTIFICATE))
        return self.sign_code

    def undo_signing(self, argv):
        """mars-undo sign-images: each of its images signed in place, the rest left alone."""
        if self.undo_code == 0:
            for path in self.undo_images.glob("*.efi"):
                if not is_signed(path):
                    path.write_bytes(signed_pe(path.read_bytes(), DB_CERTIFICATE))
        return self.undo_code

    def run_whole(self, argv, timeout):
        self.timeouts.append((argv[1], timeout))
        return self.commands.run(argv)

    def undo_runs(self):
        return [argv[1:] for argv in self.commands.argvs if argv[0] == str(self.mars_undo)]

    def enrolling(self, argv):
        self.now += self.enrol_takes
        if self.enrol_code == 0:
            self.firmware(False, OWN_CERTIFICATE)
        return self.enrol_code

    def creating(self, argv):
        if self.create_code == 0:
            self.make_keys()
        return self.create_code

    def registered(self):
        return json.loads(self.files_db.read_text()) if self.files_db.exists() else {}

    def sign_all(self):
        for path in self.all_boot_files():
            path.write_bytes(signed_pe(self.unsigned_bytes(path), DB_CERTIFICATE))

    def register_all(self):
        self.files_db.write_text(json.dumps(self.all_registered()))

    def all_registered(self):
        return {str(source): {"file": str(source), "output_file": str(target)}
                for source, target in ((self.systemd_boot, self.signed_copy), (self.image, self.image),
                                       (self.loaders[0], self.loaders[0]), (self.loaders[1], self.loaders[1]))}

    def make_keys(self, keys=None):
        for name in secureboot.KEY_NAMES:
            folder = (keys or self.keys) / name
            folder.mkdir(parents=True)
            (folder / f"{name}.key").write_text("key\n")
            (folder / f"{name}.pem").write_text(pem({"PK": OWN_CERTIFICATE, "db": DB_CERTIFICATE}.get(name, VENDOR_CERTIFICATE)))

    def firmware(self, setup_mode: bool, platform_key: bytes | None = None):
        mode = f"SetupMode-{secureboot.GLOBAL}"
        (self.efivars / mode).write_bytes(ATTRIBUTES[:4] + (b"\x01" if setup_mode else b"\x00"))
        if platform_key is not None:
            (self.efivars / secureboot.PLATFORM_KEY).write_bytes(signature_list(platform_key))

    def ends(self) -> float:
        return self.now + secureboot.SERVICE_WITHIN_SECONDS

    def asked(self, request: str) -> str:
        caller = secureboot.Caller(os.getpid(), os.getuid(), self.own_pidfd)
        return secureboot.answer(request, lambda: caller, self.ends())

    def status(self) -> dict:
        told = self.asked("status\n")
        self.assertTrue(told.startswith("ok "), told)
        return json.loads(told[3:])

    def keys_found(self) -> bool:
        settings = secureboot.sbctl_settings()
        return settings is not None and secureboot.have_keys(settings.keydir)

    def sbctl_runs(self):
        return [argv[1:] for argv in self.commands.argvs if argv[0] == "sbctl"]

    def changes(self):
        return self.sbctl_runs()

    def enrolments(self):
        return [run for run in self.sbctl_runs() if run[0] == "enroll-keys"]

    def signs(self):
        return [run[-1] for run in self.sbctl_runs() if run[0] == "sign"]


class Status(SecureBootCase):
    def test_the_image_alone_makes_it_apply_and_sbctl_never_runs(self):
        self.assertEqual(self.status(), {"image": True, "enrolled": "no", "other_os": False,
                                         "sbctl": True, "finished": False, "fwupd": False})
        self.image.unlink()
        self.assertEqual(self.status(), {"image": False, "enrolled": "no", "other_os": False,
                                         "sbctl": True, "finished": False, "fwupd": False})
        self.assertEqual(self.sbctl_runs(), [])

    def test_sbctls_platform_key_in_the_firmware_reads_as_enrolled_earlier(self):
        self.make_keys()
        self.firmware(False, OWN_CERTIFICATE)
        self.assertEqual(self.status(), {"image": True, "enrolled": "earlier", "other_os": False,
                                         "sbctl": True, "finished": False, "fwupd": True})

    def test_keys_put_in_during_this_boot_say_so_and_from_another_boot_dont(self):
        self.make_keys()
        self.firmware(False, OWN_CERTIFICATE)
        self.enrolled_in.write_text(THIS_BOOT + "\n")
        self.assertEqual(self.status()["enrolled"], "this_boot")
        self.enrolled_in.write_text(LAST_BOOT + "\n")
        self.assertEqual(self.status()["enrolled"], "earlier")

    def test_this_boot_counts_only_while_the_keys_are_in(self):
        self.make_keys()
        self.firmware(True)
        self.enrolled_in.write_text(THIS_BOOT + "\n")
        self.assertEqual(self.status()["enrolled"], "no")

    def test_another_platform_key_is_not_enrolled(self):
        self.make_keys()
        self.firmware(False, VENDOR_CERTIFICATE)
        self.assertEqual(self.status()["enrolled"], "no")

    def test_a_platform_key_without_its_certificate_is_not_enrolled(self):
        self.make_keys()
        self.firmware(False, OWN_CERTIFICATE)
        (self.keys / "PK/PK.pem").unlink()
        self.assertEqual(self.status()["enrolled"], "no")


class Signatures(SecureBootCase):
    def file(self, content: bytes) -> str:
        path = Path(self.tmp.name) / "probe.efi"
        path.write_bytes(content)
        return str(path)

    def test_a_signature_by_this_machines_db_key_counts(self):
        for magic in (0x20B, 0x10B):
            with self.subTest(magic=magic):
                self.assertTrue(secureboot.signed_by(self.file(signed_pe(pe(0, magic=magic), DB_CERTIFICATE)),
                                                     DB_CERTIFICATE))

    def test_another_keys_signature_or_none_doesnt(self):
        self.assertFalse(secureboot.signed_by(self.file(signed_pe(UNSIGNED, VENDOR_CERTIFICATE)), DB_CERTIFICATE))
        self.assertFalse(secureboot.signed_by(self.file(UNSIGNED), DB_CERTIFICATE))
        self.assertTrue(secureboot.carries_signature(self.file(signed_pe(UNSIGNED, VENDOR_CERTIFICATE))))

    def test_the_certificate_must_be_inside_the_certificate_table(self):
        outside = UNSIGNED + DB_CERTIFICATE
        self.assertFalse(secureboot.signed_by(self.file(outside), DB_CERTIFICATE))
        signed = signed_pe(UNSIGNED, VENDOR_CERTIFICATE) + DB_CERTIFICATE
        self.assertFalse(secureboot.signed_by(self.file(signed), DB_CERTIFICATE))

    def test_a_table_past_the_end_of_the_file_or_too_long_doesnt_count(self):
        signed = bytearray(signed_pe(UNSIGNED, DB_CERTIFICATE))
        security = security_directory(signed)
        cut = bytes(signed[:-8])
        self.assertFalse(secureboot.signed_by(self.file(cut), DB_CERTIFICATE))
        signed[security + 4:security + 8] = (secureboot.PE_CERTIFICATE_TABLE_MOST_BYTES + 8).to_bytes(4, "little")
        self.assertFalse(secureboot.signed_by(self.file(bytes(signed)), DB_CERTIFICATE))

    def test_no_certificate_files_and_missing_files_count_as_unsigned(self):
        signed = self.file(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.assertFalse(secureboot.signed_by(signed, b""))
        self.assertFalse(secureboot.signed_by(str(Path(self.tmp.name) / "gone.efi"), DB_CERTIFICATE))
        for content in (b"", b"MZ", b"MZ" + bytes(62), DB_CERTIFICATE):
            with self.subTest(content=content[:4]):
                self.assertFalse(secureboot.signed_by(self.file(content), DB_CERTIFICATE))


class Enrolling(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def signed_beside(self, source, target):
        return ["sign", "-o", f"{target}{secureboot.BESIDE}", str(source)]

    def test_anything_but_a_bare_verb_is_refused_and_nothing_runs(self):
        for request in ("", "\n", "sign\n", "ENROLL\n", "enroll /tmp/evil.efi\n",
                        "enroll --yes-this-might-brick-my-machine\n", "status --json\n",
                        "enroll\x00\n", "enroll\nstatus\n", "verify\n", "reset\n", "finish\n"):
            with self.subTest(request=request):
                self.assertEqual(self.asked(request), secureboot.NOT_A_REQUEST)
        self.assertEqual(self.commands.argvs, [])

    def test_the_unsigned_boot_files_are_signed_beside_and_renamed_then_the_keys_go_in(self):
        self.loaders[0].write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.changes(), [self.signed_beside(self.systemd_boot, self.signed_copy),
                                          self.signed_beside(self.image, self.image),
                                          self.signed_beside(self.loaders[1], self.loaders[1]),
                                          ["enroll-keys", "--microsoft"]])
        self.assertEqual(self.registered(), self.all_registered())
        self.assertTrue(all(is_signed(path) for path in self.all_boot_files()))
        self.assertEqual(self.systemd_boot.read_bytes(), UNSIGNED)
        self.assertEqual([path.name for path in Path(self.tmp.name).rglob(f"*{secureboot.BESIDE}")], [])
        self.assertEqual(self.commands.given("pkcheck", "--action-id", secureboot.ENROLL), [None])

    def test_polkits_ask_has_a_deadline(self):
        self.asked("enroll\n")
        self.assertEqual(self.asks, [{"within": secureboot.ASK_WITHIN_SECONDS}])
        self.assertLess(secureboot.ASK_WITHIN_SECONDS + 2 * secureboot.SBCTL_WITHIN_SECONDS,
                        secureboot.SERVICE_WITHIN_SECONDS)

    def test_an_enrolment_remembers_this_boot(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.enrolled_in.read_text().strip(), THIS_BOOT)
        self.assertEqual(self.status()["enrolled"], "this_boot")

    def test_a_missing_loader_is_left_alone(self):
        self.loaders[1].unlink()
        self.systemd_boot.unlink()
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.signs(), [str(self.image), str(self.loaders[0])])

    def test_the_firmwares_volatile_default_lists_are_kept(self):
        for db, flag in ((ATTRIBUTES, "KEK"), (VOLATILE, "db,KEK")):
            with self.subTest(flag=flag):
                self.firmware(True)
                (self.efivars / secureboot.PLATFORM_KEY).unlink(missing_ok=True)
                (self.efivars / f"dbDefault-{secureboot.GLOBAL}").write_bytes(db + b"list")
                (self.efivars / f"KEKDefault-{secureboot.GLOBAL}").write_bytes(VOLATILE + b"list")
                self.assertEqual(self.asked("enroll\n"), "ok")
                self.assertEqual(self.enrolments()[-1],
                                 ["enroll-keys", "--microsoft", f"--firmware-builtin={flag}"])

    def test_a_refused_password_changes_nothing(self):
        self.authorized = False
        self.assertEqual(self.asked("enroll\n"), "denied")
        self.assertEqual(self.sbctl_runs(), [])

    def test_a_caller_that_cant_be_named_is_denied(self):
        def unnamed():
            raise OSError("no SO_PEERPIDFD")
        self.assertEqual(secureboot.answer("enroll\n", unnamed, self.ends()), "denied")
        self.assertEqual(self.sbctl_runs(), [])

    def test_outside_setup_mode_it_is_refused_before_any_ask(self):
        self.firmware(False)
        self.assertEqual(self.asked("enroll\n"), secureboot.NOT_SETUP_MODE)
        self.assertEqual(self.commands.given("pkcheck"), [])
        self.assertEqual(self.sbctl_runs(), [])

    def test_another_platform_key_put_in_during_the_ask_is_refused(self):
        self.during_ask = lambda: self.firmware(False, VENDOR_CERTIFICATE)
        self.assertEqual(self.asked("enroll\n"), secureboot.NOT_SETUP_MODE)
        self.assertEqual(self.changes(), [])
        self.assertFalse(self.enrolled_in.exists())

    def test_our_keys_put_in_during_the_ask_are_finished_and_never_enrolled_again(self):
        self.during_ask = lambda: self.firmware(False, OWN_CERTIFICATE)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.enrolments(), [])
        self.assertTrue(all(is_signed(path) for path in self.all_boot_files()))
        self.assertEqual(self.registered(), self.all_registered())
        self.assertFalse(self.enrolled_in.exists())

    def test_without_the_image_it_is_refused(self):
        self.image.unlink()
        self.assertEqual(self.asked("enroll\n"), secureboot.NO_IMAGE)
        self.assertEqual(self.commands.given("pkcheck"), [])

    def test_sbctls_last_words_are_the_failure(self):
        self.sign_all()
        self.enrol_code = 1
        self.enrol_words = "Enrolling keys to EFI variables...\n✗ Failed to enroll keys: permission denied\n"
        self.assertEqual(self.asked("enroll\n"), "failed: Failed to enroll keys: permission denied")
        self.assertFalse(self.enrolled_in.exists())

    def test_a_silent_failure_still_says_so(self):
        self.sign_all()
        self.enrol_code = 1
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SILENT)

    def test_a_failed_sign_stops_before_enrolling_and_leaves_the_file_as_it_was(self):
        self.sign_code = 1
        self.assertTrue(self.asked("enroll\n").startswith("failed: "))
        self.assertEqual(self.enrolments(), [])
        self.assertEqual(self.signed_copy.exists(), False)
        self.assertEqual(self.image.read_bytes(), UNSIGNED)
        self.assertEqual(self.registered(), {})

    def test_a_sign_that_signed_nothing_stops_before_enrolling(self):
        def copied(argv):
            shutil.copyfile(argv[-1], argv[argv.index("-o") + 1])
            return 0
        self.commands.answers[("sbctl", "sign")] = (copied, "")
        self.assertEqual(self.asked("enroll\n"),
                         secureboot.not_signed(list(map(str, self.all_boot_files()))))
        self.assertEqual(self.enrolments(), [])
        self.assertEqual(self.registered(), {})

    def test_a_sign_by_another_key_stops_before_enrolling(self):
        def by_another_key(argv):
            Path(argv[argv.index("-o") + 1]).write_bytes(signed_pe(Path(argv[-1]).read_bytes(), VENDOR_CERTIFICATE))
            return 0
        self.commands.answers[("sbctl", "sign")] = (by_another_key, "")
        self.assertTrue(self.asked("enroll\n").startswith("failed: still not signed: "))
        self.assertEqual(self.enrolments(), [])

    def test_a_sign_that_wrote_nothing_stops_before_enrolling(self):
        self.commands.answers[("sbctl", "sign")] = (0, "")
        self.assertTrue(self.asked("enroll\n").startswith(f"failed: {self.signed_copy}: "))
        self.assertEqual(self.enrolments(), [])

    def enrolled_then_lost(self, argv):
        self.image.write_bytes(UNSIGNED)
        return self.enrolling(argv)

    def test_a_file_unsigned_after_enrolling_is_signed_once_more(self):
        self.commands.answers[("sbctl", "enroll-keys")] = (self.enrolled_then_lost, "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertTrue(is_signed(self.image))
        self.assertEqual(self.signs()[-1], str(self.image))
        self.assertEqual(self.enrolled_in.read_text().strip(), THIS_BOOT)

    def test_a_file_still_unsigned_after_enrolling_says_the_keys_went_in(self):
        def enrolled_then_unsignable(argv):
            self.sign_code = 1
            return self.enrolled_then_lost(argv)
        self.commands.answers[("sbctl", "enroll-keys")] = (enrolled_then_unsignable, "")
        with contextlib.redirect_stderr(io.StringIO()):
            told = self.asked("enroll\n")
        self.assertEqual(told, f"failed: the keys went in, but {self.image} isn't signed. "
                               "Don't restart until it is.")
        self.assertEqual(self.status()["enrolled"], "this_boot")

    def test_several_files_unsigned_after_enrolling_are_named_together(self):
        def enrolled_then_all_lost(argv):
            self.sign_code = 1
            self.image.write_bytes(UNSIGNED)
            self.loaders[0].write_bytes(UNSIGNED)
            return self.enrolling(argv)
        self.commands.answers[("sbctl", "enroll-keys")] = (enrolled_then_all_lost, "")
        with contextlib.redirect_stderr(io.StringIO()):
            told = self.asked("enroll\n")
        self.assertEqual(told, f"failed: the keys went in, but {self.image}, {self.loaders[0]} aren't "
                               "signed. Don't restart until they are.")

    def test_a_sign_cut_off_by_its_timeout_leaves_the_loader_whole_and_enrols_nothing(self):
        def cut_off(argv):
            Path(argv[argv.index("-o") + 1]).write_bytes(b"M")
            raise subprocess.TimeoutExpired(argv, secureboot.SBCTL_WITHIN_SECONDS)
        self.commands.answers[("sbctl", "sign")] = (cut_off, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertEqual(self.enrolments(), [])
        self.assertFalse(self.signed_copy.exists())
        self.assertFalse(Path(f"{self.signed_copy}{secureboot.BESIDE}").exists())

    def test_nothing_that_writes_starts_without_the_time_to_finish(self):
        with mock.patch.object(secureboot, "SERVICE_WITHIN_SECONDS", secureboot.SBCTL_WITHIN_SECONDS - 1):
            self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertEqual(self.changes(), [])


class StatusMore(SecureBootCase):
    def test_windows_on_the_esp_is_told_so_the_bitlocker_prompt_can_be_warned_of(self):
        self.assertFalse(self.status()["other_os"])
        (self.esp / "EFI/Microsoft/Boot").mkdir(parents=True)
        self.assertTrue(self.status()["other_os"])
        self.make_keys()
        self.assertTrue(self.status()["other_os"])

    def test_keys_are_read_where_sbctl_conf_puts_them(self):
        elsewhere = Path(self.tmp.name) / "mars/boot/keys"
        self.make_keys(elsewhere)
        self.assertFalse(self.keys_found())
        self.sbctl_conf.write_text(f"---\nlandlock: true\nkeydir: '{elsewhere}'  # the installer's\n"
                                   "keys:\n  pk:\n    pubkey: /nowhere/PK.pem\n")
        self.assertTrue(self.keys_found())

    def test_sbctls_old_folder_counts_only_without_a_settings_file(self):
        old = Path(self.tmp.name) / "secureboot"
        self.make_keys(old / "keys")
        self.assertTrue(self.keys_found())
        self.sbctl_conf.write_text("landlock: true\n")
        self.assertFalse(self.keys_found())

    def test_a_setting_that_isnt_a_plain_absolute_path_is_unreadable(self):
        for line in ("keydir: keys\n", "keydir:\n", "files_db: ~/files.json\n", "keydir: [/a]\n"):
            with self.subTest(line=line):
                self.sbctl_conf.write_text(line)
                self.assertIsNone(secureboot.sbctl_settings())
        self.sbctl_conf.write_text("  keydir: relative-but-nested\nbundles_db: x\n")
        self.assertEqual(secureboot.sbctl_settings().keydir, str(self.keys))

    def test_status_never_runs_sbctl_so_it_answers_even_past_the_deadline(self):
        self.make_keys()
        told = secureboot.answer("status\n", lambda: None, self.now)
        self.assertTrue(told.startswith("ok "), told)
        self.assertEqual(self.sbctl_runs(), [])


class MarsSbctlSettings(unittest.TestCase):
    conf = support.REPO / "root/etc/sbctl/sbctl.conf"
    home = "/var/lib/mars-boot/sbctl"

    def settings(self) -> dict:
        lines = [line for line in self.conf.read_text().splitlines()
                 if line.strip() and not line.startswith("#")]
        return dict((key, value.strip()) for key, _, value in (line.partition(":") for line in lines))

    def test_the_keys_and_lists_live_on_the_subvolume_an_undo_never_rolls_back(self):
        with mock.patch.object(secureboot, "SBCTL_CONF", str(self.conf)):
            self.assertEqual(secureboot.sbctl_settings(),
                             secureboot.Sbctl(f"{self.home}/keys", f"{self.home}/files.json"))
        settings = self.settings()
        self.assertEqual(settings.pop("landlock"), "true")
        self.assertEqual(settings, {"keydir": f"{self.home}/keys", "guid": f"{self.home}/GUID",
                                    "files_db": f"{self.home}/files.json",
                                    "bundles_db": f"{self.home}/bundles.json"})


class EnrollingMore(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)
        self.undo_esp = [self.image.with_name("undo-3.efi"), self.image.with_name("undo-4.efi")]
        self.undo_kept = [self.undo_images / "3.efi", self.undo_images / "4.efi"]
        self.by_sum = self.undo_images / "by-sum"
        self.by_sum.mkdir(parents=True)
        for path in self.undo_esp:
            path.write_bytes(UNSIGNED)
        for number, path in enumerate(self.undo_kept):
            stored = self.by_sum / f"{number:064x}.efi"
            stored.write_bytes(UNSIGNED)
            path.hardlink_to(stored)
        self.undo_esp[1].write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.entries = self.esp / "loader/entries"
        self.entries.mkdir(parents=True)
        (self.entries / "mars.conf").write_text("title Mars\nsort-key mars-1\nuki /EFI/mars/mars.efi\n")
        for number in (3, 4):
            (self.entries / f"mars-undo-{number}.conf").write_text(
                f"title Undo the update of today\nuki /EFI/mars/undo-{number}.efi\n")

    def test_undo_copies_are_signed_but_never_registered_and_mars_undo_signs_its_images(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertTrue(all(is_signed(path) for path in (*self.undo_esp, *self.undo_kept)))
        beside = self.signs()
        self.assertEqual(beside[-1:], [str(self.undo_esp[0])])
        self.assertNotIn(str(self.undo_esp[1]), beside)
        self.assertFalse({str(path) for path in self.undo_kept} & set(beside))
        self.assertEqual(self.undo_runs(), [["sign-images"]])
        for number, path in enumerate(self.undo_kept):
            self.assertTrue(path.samefile(self.by_sum / f"{number:064x}.efi"))
        copies = {str(path) for path in (*self.undo_esp, *self.undo_kept)}
        self.assertFalse(copies & set(self.registered()))
        self.assertEqual([path.name for path in Path(self.tmp.name).rglob(f"*{secureboot.BESIDE}")], [])

    def test_undo_images_are_verified_by_the_helper_and_signed_again_by_mars_undo(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.commands.argvs.clear()
        self.undo_kept[0].write_bytes(UNSIGNED)
        self.firmware(False, OWN_CERTIFICATE)
        self.assertFalse(self.status()["finished"])
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.signs(), [])
        self.assertEqual(self.undo_runs(), [["sign-images"]])
        self.assertTrue(self.status()["finished"])

    def test_mars_undo_gets_the_time_left(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertIn(("sign-images", secureboot.SERVICE_WITHIN_SECONDS), self.timeouts)

    def test_mars_undo_isnt_started_without_enough_time_left(self):
        def slow(argv):
            if argv[-1] == str(self.undo_esp[0]):
                self.now += secureboot.SERVICE_WITHIN_SECONDS - secureboot.SBCTL_WITHIN_SECONDS
            return self.signing(argv)
        self.commands.answers[("sbctl", "sign")] = (slow, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertEqual(self.undo_runs(), [])
        self.assertEqual(self.enrolments(), [])

    def test_only_numbered_images_are_mars_undos(self):
        (self.undo_images / "old.efi").write_bytes(UNSIGNED)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertTrue(self.status()["finished"])

    def test_mars_undo_isnt_asked_when_its_images_are_signed(self):
        for path in self.undo_kept:
            path.write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.undo_runs(), [])

    def test_images_mars_undo_wont_sign_stop_it_before_enrolling_in_its_words(self):
        self.undo_code = 1
        self.undo_words = "mars-undo: sbctl couldn't sign it: no space\n"
        self.assertEqual(self.asked("enroll\n"), "failed: mars-undo: sbctl couldn't sign it: no space")
        self.assertEqual(self.enrolments(), [])
        self.assertEqual(self.undo_kept[1].read_bytes(), UNSIGNED)
        self.assertTrue(is_signed(self.image))

    def test_mars_undo_failing_silently_is_said_so(self):
        self.undo_code = 1
        self.assertEqual(self.asked("enroll\n"), secureboot.UNDO_SILENT)

    def test_without_mars_undo_its_images_stay_unsigned_and_nothing_is_enrolled(self):
        self.mars_undo.unlink()
        self.assertEqual(self.asked("enroll\n"),
                         secureboot.not_signed([str(path) for path in self.undo_kept]))
        self.assertEqual(self.undo_runs(), [])
        self.assertEqual(self.enrolments(), [])

    def test_with_the_keys_in_a_failing_mars_undo_still_lets_the_boot_files_be_signed(self):
        self.firmware(False, OWN_CERTIFICATE)
        self.undo_code = 1
        told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.keys_in_unsigned([str(path) for path in self.undo_kept]))
        self.assertTrue(all(is_signed(path) for path in (*self.all_boot_files(), *self.undo_esp)))

    def test_a_copy_that_wont_sign_stops_before_enrolling(self):
        def refused(argv):
            if argv[-1] == str(self.undo_esp[0]):
                return 1
            return self.signing(argv)
        self.commands.answers[("sbctl", "sign")] = (refused, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SILENT)
        self.assertEqual(self.enrolments(), [])
        self.assertEqual(self.undo_esp[0].read_bytes(), UNSIGNED)

    def test_an_entry_starting_an_unsigned_file_not_ours_is_refused_before_any_ask(self):
        (self.esp / "vmlinuz-linux").write_bytes(pe(0))
        (self.entries / "arch.conf").write_text("title  Arch Linux\nlinux\t\\vmlinuz-linux\ninitrd /initramfs-linux.img\n")
        told = self.asked("enroll\n")
        self.assertEqual(told, 'refused: "Arch Linux" in the boot menu starts vmlinuz-linux, which '
                               "isn't signed, so it wouldn't start with Secure Boot on")
        self.assertEqual(self.commands.argvs, [])
        self.assertEqual((self.esp / "vmlinuz-linux").read_bytes(), pe(0))

    def test_an_image_systemd_boot_lists_by_itself_counts_too(self):
        (self.esp / "EFI/Linux").mkdir(parents=True)
        (self.esp / "EFI/Linux/other.efi").write_bytes(b"MZ")
        self.assertIn('"other.efi"', self.asked("enroll\n"))
        self.assertEqual(self.sbctl_runs(), [])

    def test_entries_others_signed_or_missing_files_and_initrds_dont_stop_it(self):
        (self.esp / "EFI/Microsoft/Boot").mkdir(parents=True)
        (self.esp / "EFI/Microsoft/Boot/bootmgfw.efi").write_bytes(pe(2048))
        (self.entries / "windows.conf").write_text("title Windows\nefi /EFI/Microsoft/Boot/bootmgfw.efi\n")
        (self.entries / "gone.conf").write_text("title Gone\nlinux /vmlinuz-gone\n")
        (self.esp / "initramfs-linux.img").write_bytes(b"cpio")
        (self.entries / "ramdisk.conf").write_text("title R\nuki /EFI/MARS/MARS.EFI\ninitrd /initramfs-linux.img\n")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual((self.esp / "EFI/Microsoft/Boot/bootmgfw.efi").read_bytes(), pe(2048))
        self.assertNotIn("bootmgfw.efi", " ".join(map(" ".join, self.changes())))

    def test_an_entry_appearing_during_the_ask_is_still_caught(self):
        def added():
            (self.esp / "vmlinuz-linux").write_bytes(pe(0))
            (self.entries / "arch.conf").write_text("linux /vmlinuz-linux\n")
        self.during_ask = added
        self.assertIn("vmlinuz-linux", self.asked("enroll\n"))
        self.assertEqual(self.changes(), [])


class OtherLoaders(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def loader(self, relative: str, content: bytes) -> Path:
        path = self.esp / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        return path

    def refusal(self, relative: str) -> str:
        return f"refused: {relative} has no signature, so it wouldn't start with Secure Boot on"

    def test_an_unsigned_loader_of_another_system_is_refused_by_name_before_any_ask(self):
        grub = self.loader("EFI/ubuntu/grubx64.efi", pe(0))
        self.assertEqual(self.asked("enroll\n"), self.refusal("EFI/ubuntu/grubx64.efi"))
        self.assertEqual(self.commands.argvs, [])
        self.assertEqual(grub.read_bytes(), pe(0))

    def test_a_loader_named_in_capitals_counts_too(self):
        self.loader("EFI/Other/LOADER.EFI", b"MZ")
        self.assertEqual(self.asked("enroll\n"), self.refusal("EFI/Other/LOADER.EFI"))

    def test_an_unsigned_shell_at_the_esps_root_is_refused(self):
        self.loader("shellx64.efi", pe(0))
        self.assertEqual(self.asked("enroll\n"), self.refusal("shellx64.efi"))
        self.assertEqual(self.commands.argvs, [])

    def test_an_unsigned_loader_appearing_during_the_ask_is_still_caught(self):
        self.during_ask = lambda: self.loader("EFI/arch/grubx64.efi", pe(0))
        self.assertEqual(self.asked("enroll\n"), self.refusal("EFI/arch/grubx64.efi"))
        self.assertEqual(self.changes(), [])

    def test_signed_loaders_and_the_folders_not_checked_are_left_alone(self):
        shim = self.loader("EFI/ubuntu/shimx64.efi", pe(2048))
        shell = self.loader("shellx64.efi", pe(2048))
        for relative in ("EFI/Microsoft/x.efi", "EFI/BOOT/fbx64.efi", "EFI/systemd/other.efi",
                         "EFI/mars/other.efi", "EFI/ubuntu/deeper/grubx64.efi", "EFI/ubuntu/notes.txt"):
            self.loader(relative, b"MZ")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual((shim.read_bytes(), shell.read_bytes()), (pe(2048), pe(2048)))
        touched = " ".join(map(" ".join, self.changes()))
        for name in ("shimx64.efi", "shellx64.efi", "fbx64.efi", "other.efi"):
            self.assertNotIn(name, touched)

    def test_systemd_boot_as_the_fallback_loader_is_signed_and_registered(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        fallback = str(self.loaders[1])
        self.assertIn(["sign", "-o", f"{fallback}{secureboot.BESIDE}", fallback], self.changes())
        self.assertEqual(self.registered()[fallback]["output_file"], fallback)
        self.assertTrue(secureboot.is_systemd_boot(fallback))

    def test_an_unsigned_fallback_loader_that_isnt_systemd_boot_is_refused(self):
        for content in (pe(0), pe(0, (b".text", b".sdmagi")), b"MZ"):
            with self.subTest(content=content[:8]):
                self.loaders[1].write_bytes(content)
                self.assertEqual(self.asked("enroll\n"), self.refusal("EFI/BOOT/BOOTX64.EFI"))
                self.assertEqual(self.sbctl_runs(), [])
                self.assertEqual(self.loaders[1].read_bytes(), content)

    def test_a_signed_fallback_loader_that_isnt_systemd_boot_is_left_alone(self):
        self.loaders[1].write_bytes(pe(2048))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.loaders[1].read_bytes(), pe(2048))
        self.assertNotIn(str(self.loaders[1]), " ".join(map(" ".join, self.changes())))
        self.assertNotIn(str(self.loaders[1]), self.registered())


class Updating(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def unit_settings(self, key: str) -> list[str]:
        unit = (support.REPO / "root/etc/systemd/system/mars-secureboot@.service").read_text()
        settings = [line.partition("=") for line in unit.splitlines() if not line.startswith("#")]
        return [path for name, _, value in settings if name == key for path in value.split()]

    def test_an_update_running_is_refused_before_the_ask(self):
        self.pacman_lock.write_text("")
        self.assertEqual(self.asked("enroll\n"), secureboot.UPDATING)
        self.assertEqual(secureboot.UPDATING,
                         "refused: an update is running; try again when it finishes")
        self.assertEqual(self.commands.given("pkcheck"), [])
        self.assertEqual(self.sbctl_runs(), [])
        self.assertTrue(self.pacman_lock.exists())
        self.pacman_lock.unlink()
        self.assertEqual(self.asked("enroll\n"), "ok")

    def test_an_update_starting_during_the_ask_is_refused_and_its_lock_left(self):
        self.during_ask = lambda: self.pacman_lock.write_text("pacman's")
        self.assertEqual(self.asked("enroll\n"), secureboot.UPDATING)
        self.assertEqual(self.changes(), [])
        self.assertEqual(self.pacman_lock.read_text(), "pacman's")

    def test_the_update_check_is_made_holding_the_lock(self):
        with open(self.lock, "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            self.pacman_lock.write_text("")
            self.assertEqual(self.asked("enroll\n"), secureboot.BUSY)

    def test_pacmans_lock_is_held_from_the_first_sign_to_the_last_and_removed_after(self):
        seen = []

        def watched(answer):
            def run(argv):
                seen.append((argv[1], self.pacman_lock.exists()))
                return answer(argv)
            return run
        self.keys_gone()
        for verb, answer in (("sign", self.signing), ("enroll-keys", self.enrolling),
                             ("create-keys", self.creating)):
            self.commands.answers[("sbctl", verb)] = (watched(answer), "")
        self.commands.answers[("sbctl", "enroll-keys")] = (watched(self.enrolled_then_lost), "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual([verb for verb, _ in seen],
                         ["create-keys", "sign", "sign", "sign", "sign", "enroll-keys", "sign"])
        self.assertTrue(all(held for _, held in seen))
        self.assertFalse(self.pacman_lock.exists())

    def keys_gone(self):
        shutil.rmtree(self.keys)

    def enrolled_then_lost(self, argv):
        self.image.write_bytes(UNSIGNED)
        return self.enrolling(argv)

    def test_pacmans_lock_is_removed_after_a_failure_or_a_timeout(self):
        self.sign_code = 1
        self.assertTrue(self.asked("enroll\n").startswith("failed: "))
        self.assertFalse(self.pacman_lock.exists())

        def stopped(argv):
            raise subprocess.TimeoutExpired(argv, secureboot.SBCTL_WITHIN_SECONDS)
        self.commands.answers[("sbctl", "sign")] = (stopped, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertFalse(self.pacman_lock.exists())

    def test_a_lock_that_isnt_ours_any_more_is_left(self):
        def replaced(argv):
            self.pacman_lock.unlink()
            self.pacman_lock.write_text("pacman's")
            return self.enrolling(argv)
        self.commands.answers[("sbctl", "enroll-keys")] = (replaced, "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.pacman_lock.read_text(), "pacman's")

    def test_the_unit_can_make_pacmans_lock_but_not_change_its_database(self):
        self.assertIn("-/var/lib/pacman", self.unit_settings("ReadWritePaths"))
        self.assertEqual(self.unit_settings("ReadOnlyPaths"), ["-/var/lib/pacman/local", "-/var/lib/pacman/sync"])
        self.assertIn('PACMAN_LOCK = "/var/lib/pacman/db.lck"\n', (support.HELPERS / "secureboot").read_text())
        hiding = [value for key in ("InaccessiblePaths", "TemporaryFileSystem", "ProtectSystem")
                  for value in self.unit_settings(key)]
        self.assertEqual(hiding, ["strict"])

    def test_the_unit_can_write_each_signed_copy_beside_its_source(self):
        helper = (support.HELPERS / "secureboot").read_text()
        written = self.unit_settings("ReadWritePaths")
        for name in ("SYSTEMD_BOOT", "FWUPD_LOADER"):
            source = helper.split(f'\n{name} = "', 1)[1].split('"', 1)[0]
            with self.subTest(name=name):
                self.assertIn(f"-{os.path.dirname(source)}", written)

    def test_the_unit_writes_sbctls_state_only_on_the_boot_state_subvolume(self):
        written = self.unit_settings("ReadWritePaths")
        self.assertIn("-/var/lib/mars-boot/sbctl", written)
        self.assertEqual(self.unit_settings("StateDirectory"), ["mars-secureboot"])


class SystemErrors(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def test_a_lock_that_cant_be_opened_is_a_failure_in_plain_words(self):
        with mock.patch.object(secureboot, "LOCK", str(Path(self.tmp.name) / "gone/lock")):
            self.assertEqual(self.asked("enroll\n"), "failed: No such file or directory")
        self.assertEqual(self.sbctl_runs(), [])

    def test_a_lock_that_cant_be_taken_is_a_failure_in_plain_words(self):
        def refused(fd, operation):
            raise OSError(37, "No locks available")
        with mock.patch.object(secureboot.fcntl, "flock", refused):
            self.assertEqual(self.asked("enroll\n"), "failed: No locks available")
        self.assertEqual(self.commands.given("pkcheck"), [])

    def test_pacmans_lock_that_cant_be_made_is_a_failure_in_plain_words(self):
        with mock.patch.object(secureboot, "PACMAN_LOCK", str(Path(self.tmp.name) / "gone/db.lck")):
            self.assertEqual(self.asked("enroll\n"), "failed: No such file or directory")
        self.assertEqual(self.sbctl_runs(), [])

    def test_sbctl_that_wont_start_before_the_keys_is_a_failure_in_plain_words(self):
        def missing(argv):
            raise FileNotFoundError(2, "No such file or directory", "sbctl")
        self.commands.answers[("sbctl", "sign")] = (missing, "")
        self.assertEqual(self.asked("enroll\n"), "failed: No such file or directory")
        self.assertEqual(self.enrolments(), [])
        self.assertFalse(self.pacman_lock.exists())


class Registration(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)
        self.sign_all()

    def test_the_files_updates_sign_again_are_added_and_other_entries_kept(self):
        other = {"/boot/vmlinuz-linux": {"file": "/boot/vmlinuz-linux", "output_file": "/boot/vmlinuz-linux"},
                 "/odd": "kept as it was"}
        self.files_db.write_text(json.dumps(other))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.registered(), {**other, **self.all_registered()})
        self.assertEqual(self.changes(), [["enroll-keys", "--microsoft"]])

    def test_files_db_is_written_beside_synced_and_renamed_before_the_keys_go_in(self):
        events = []
        real_fsync, real_replace = os.fsync, os.replace

        def fsync(fd):
            events.append(("fsync", os.readlink(f"/proc/self/fd/{fd}")))
            return real_fsync(fd)

        def replace(source, target):
            events.append(("replace", os.fspath(target)))
            return real_replace(source, target)

        def enrolling(argv):
            events.append(("enroll-keys", ""))
            return self.enrolling(argv)
        self.commands.answers[("sbctl", "enroll-keys")] = (enrolling, "")
        with mock.patch.object(secureboot.os, "fsync", fsync), mock.patch.object(secureboot.os, "replace", replace):
            self.assertEqual(self.asked("enroll\n"), "ok")
        files_db = str(self.files_db)
        at = events.index(("replace", files_db))
        self.assertEqual(events[at - 1], ("fsync", files_db + secureboot.BESIDE))
        self.assertEqual(events[at + 1], ("fsync", str(self.files_db.parent)))
        self.assertLess(at, events.index(("enroll-keys", "")))
        self.assertEqual(self.files_db.stat().st_mode & 0o777, secureboot.FILES_DB_MODE)
        self.assertFalse(Path(files_db + secureboot.BESIDE).exists())

    def test_files_already_listed_are_left_alone(self):
        self.register_all()
        before = self.files_db.stat().st_ino
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.changes(), [["enroll-keys", "--microsoft"]])
        self.assertEqual(self.files_db.stat().st_ino, before)

    def test_files_listed_elsewhere_or_half_are_listed_again(self):
        self.files_db.write_text(json.dumps({
            str(self.image): {"file": str(self.image), "output_file": "/x"},
            str(self.systemd_boot): {"output_file": str(self.signed_copy)}}))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.registered(), self.all_registered())

    def test_an_empty_files_db_lists_nothing_as_sbctl_reads_it(self):
        self.files_db.write_text("")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.registered(), self.all_registered())

    def test_files_db_is_the_one_sbctl_conf_names(self):
        other = Path(self.tmp.name) / "mars/boot/files.json"
        other.parent.mkdir(parents=True)
        self.sbctl_conf.write_text(f"files_db: {other}\n")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(json.loads(other.read_text()), self.all_registered())
        self.assertFalse(self.files_db.exists())

    def test_a_files_db_that_cant_be_read_is_a_plain_failure_and_kept_as_it_was(self):
        for content in ("{not json", "[]", "\"files\"", "\xff"):
            with self.subTest(content=content):
                self.files_db.write_text(content, encoding="latin-1")
                self.assertEqual(self.asked("enroll\n"), f"failed: {self.files_db} can't be read")
                self.assertEqual(self.files_db.read_text(encoding="latin-1"), content)
                self.assertEqual(self.enrolments(), [])
                self.assertFalse(self.pacman_lock.exists())

    def test_a_files_db_that_cant_be_written_is_a_plain_failure(self):
        gone = Path(self.tmp.name) / "gone/files.json"
        self.sbctl_conf.write_text(f"files_db: {gone}\n")
        self.assertEqual(self.asked("enroll\n"), f"failed: {gone}: No such file or directory")
        self.assertEqual(self.enrolments(), [])


class Finishing(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(False, OWN_CERTIFICATE)

    def test_everything_signed_and_registered_is_ok_without_asking(self):
        self.sign_all()
        self.register_all()
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.commands.argvs, [])
        self.assertFalse(self.enrolled_in.exists())

    def test_unsigned_files_are_signed_and_registered_after_the_ask_and_nothing_enrolled(self):
        self.sign_all()
        self.image.write_bytes(UNSIGNED)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.commands.given("pkcheck", "--action-id", secureboot.ENROLL), [None])
        self.assertEqual(self.changes(), [["sign", "-o", f"{self.image}{secureboot.BESIDE}", str(self.image)]])
        self.assertTrue(is_signed(self.image))
        self.assertEqual(self.registered(), self.all_registered())

    def test_signed_files_sbctl_doesnt_list_are_registered_after_the_ask(self):
        self.sign_all()
        self.files_db.write_text(json.dumps({str(self.image): self.all_registered()[str(self.image)]}))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(len(self.commands.given("pkcheck")), 1)
        self.assertEqual(self.changes(), [])
        self.assertEqual(self.registered(), self.all_registered())

    def test_keys_in_with_the_firmware_still_in_setup_mode_are_finished_too(self):
        self.firmware(True, OWN_CERTIFICATE)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.enrolments(), [])
        self.assertTrue(all(is_signed(path) for path in self.all_boot_files()))

    def test_another_systems_unsigned_loader_doesnt_stop_finishing(self):
        grub = self.esp / "EFI/ubuntu/grubx64.efi"
        grub.parent.mkdir(parents=True)
        grub.write_bytes(pe(0))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(grub.read_bytes(), pe(0))
        self.assertNotIn(str(grub), self.signs())

    def test_files_that_wont_sign_say_the_keys_went_in(self):
        self.sign_all()
        self.image.write_bytes(UNSIGNED)
        self.loaders[0].write_bytes(UNSIGNED)
        self.sign_code = 1
        with contextlib.redirect_stderr(io.StringIO()) as said:
            told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.keys_in_unsigned([str(self.image), str(self.loaders[0])]))
        self.assertTrue(told.startswith(secureboot.KEYS_IN))
        self.assertIn("signing once the keys were in", said.getvalue())
        self.assertFalse(self.pacman_lock.exists())

    def test_no_time_to_sign_says_the_keys_went_in(self):
        self.image.write_bytes(UNSIGNED)
        with mock.patch.object(secureboot, "SERVICE_WITHIN_SECONDS", secureboot.SBCTL_WITHIN_SECONDS):
            told = self.asked("enroll\n")
        self.assertTrue(told.startswith(secureboot.KEYS_IN), told)
        self.assertEqual(self.changes(), [])

    def test_a_registration_that_fails_says_the_keys_went_in(self):
        self.sign_all()
        self.files_db.write_text("{not json")
        told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.KEYS_IN_UNREGISTERED.format(f"{self.files_db} can't be read"))
        self.assertTrue(told.startswith(secureboot.KEYS_IN))

    def test_a_refused_password_finishes_nothing(self):
        self.authorized = False
        self.assertEqual(self.asked("enroll\n"), "denied")
        self.assertEqual(self.sbctl_runs(), [])
        self.assertEqual(self.registered(), {})

    def test_an_update_running_is_refused_and_one_starting_during_the_ask_too(self):
        self.pacman_lock.write_text("")
        self.assertEqual(self.asked("enroll\n"), secureboot.UPDATING)
        self.assertEqual(self.commands.given("pkcheck"), [])
        self.pacman_lock.unlink()
        self.during_ask = lambda: self.pacman_lock.write_text("")
        self.assertEqual(self.asked("enroll\n"), secureboot.UPDATING)
        self.assertEqual(self.sbctl_runs(), [])

    def test_keys_ours_from_an_earlier_boot_are_finished_and_secure_boot_on_too(self):
        (self.efivars / f"SecureBoot-{secureboot.GLOBAL}").write_bytes(ATTRIBUTES + b"\x01")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.enrolments(), [])
        self.assertEqual(self.registered(), self.all_registered())


class Keys(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.firmware(True)

    def test_a_machine_without_keys_gets_them_made_then_enrolled(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.changes()[0], ["create-keys"])
        self.assertEqual(self.enrolments(), [["enroll-keys", "--microsoft"]])
        self.assertTrue(self.keys_found())

    def test_the_keys_folder_is_made_root_only_before_create_keys(self):
        home = Path(self.tmp.name) / "mars-boot/sbctl"
        self.sbctl_conf.write_text(f"keydir: {home}/keys\nfiles_db: {home}/files.json\n")
        made = []

        def creating(argv):
            made.append(home.stat().st_mode & 0o777)
            self.make_keys(home / "keys")
            return 0
        self.commands.answers[("sbctl", "create-keys")] = (creating, "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(made, [secureboot.KEYS_FOLDER_MODE])
        self.assertIn(str(self.image), json.loads((home / "files.json").read_text()))

    def test_keys_are_made_only_after_polkit_allows_it(self):
        self.authorized = False
        self.assertEqual(self.asked("enroll\n"), "denied")
        self.assertEqual(self.sbctl_runs(), [])
        self.assertFalse(self.keys.exists())

    def test_keys_that_wont_be_made_answer_sbctls_words_and_nothing_is_signed(self):
        self.create_code = 1
        self.create_words = "✗ couldn't initialize secure boot: read-only file system\n"
        self.assertEqual(self.asked("enroll\n"), "failed: couldn't initialize secure boot: read-only file system")
        self.assertEqual(self.changes(), [["create-keys"]])
        self.assertEqual(self.image.read_bytes(), UNSIGNED)

    def test_keys_made_somewhere_else_are_still_no_keys(self):
        self.commands.answers[("sbctl", "create-keys")] = (0, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.NO_KEYS)
        self.assertEqual(self.changes(), [["create-keys"]])

    def test_existing_keys_are_never_made_again(self):
        self.make_keys()
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertNotIn(["create-keys"], self.changes())

    def test_unreadable_sbctl_settings_refuse_before_any_ask(self):
        self.sbctl_conf.write_text("keydir: keys\n")
        self.assertEqual(self.asked("enroll\n"), secureboot.UNREADABLE_SETTINGS)
        self.assertEqual(self.commands.argvs, [])


class Firmware(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def audit_mode(self, on: bool):
        (self.efivars / secureboot.AUDIT_MODE).write_bytes(ATTRIBUTES + (b"\x01" if on else b"\x00"))

    def test_audit_mode_is_refused_before_any_ask(self):
        self.audit_mode(True)
        self.assertEqual(self.asked("enroll\n"), secureboot.IN_AUDIT_MODE)
        self.assertEqual(self.commands.argvs, [])
        self.audit_mode(False)
        self.assertEqual(self.asked("enroll\n"), "ok")

    def test_audit_mode_turned_on_during_the_ask_is_refused(self):
        self.during_ask = lambda: self.audit_mode(True)
        self.assertEqual(self.asked("enroll\n"), secureboot.IN_AUDIT_MODE)
        self.assertEqual(self.changes(), [])


class Deadline(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def test_enroll_keys_stops_with_a_runs_time_still_left(self):
        self.sign_all()
        self.enrol_takes = secureboot.SERVICE_WITHIN_SECONDS - secureboot.SBCTL_WITHIN_SECONDS
        self.assertEqual(self.asked("enroll\n"), "ok")
        enrolment = [timeout for verb, timeout in self.timeouts if verb == "enroll-keys"]
        self.assertEqual(enrolment, [secureboot.SERVICE_WITHIN_SECONDS - secureboot.SBCTL_WITHIN_SECONDS])

    def test_enroll_keys_doesnt_start_without_twice_a_runs_time_left(self):
        self.sign_all()

        def slow_ask():
            self.now += secureboot.SERVICE_WITHIN_SECONDS - 2 * secureboot.SBCTL_WITHIN_SECONDS
        self.during_ask = slow_ask
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertEqual(self.enrolments(), [])
        self.assertFalse(self.enrolled_in.exists())

    def test_enroll_keys_stopped_after_the_keys_went_in_counts_as_done(self):
        self.sign_all()

        def in_then_stopped(argv):
            self.enrolling(argv)
            raise subprocess.TimeoutExpired(argv, secureboot.SBCTL_WITHIN_SECONDS)
        self.commands.answers[("sbctl", "enroll-keys")] = (in_then_stopped, "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.status()["enrolled"], "this_boot")

    def test_enroll_keys_stopped_before_the_keys_went_in_is_too_slow(self):
        self.sign_all()

        def stopped(argv):
            raise subprocess.TimeoutExpired(argv, secureboot.SBCTL_WITHIN_SECONDS)
        self.commands.answers[("sbctl", "enroll-keys")] = (stopped, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertFalse(self.enrolled_in.exists())

    def test_no_time_left_to_sign_again_after_the_keys_went_in_says_the_keys_went_in(self):
        ends = self.ends()

        def enrolled_then_lost(argv):
            self.image.write_bytes(UNSIGNED)
            self.now = ends - secureboot.SBCTL_WITHIN_SECONDS
            return self.enrolling(argv)
        self.commands.answers[("sbctl", "enroll-keys")] = (enrolled_then_lost, "")
        self.assertEqual(self.asked("enroll\n"), secureboot.KEYS_IN_UNSIGNED.format(self.image))
        self.assertEqual(self.sbctl_runs()[-1][0], "enroll-keys")

    def test_the_deadline_fits_inside_the_units_timeout_with_room(self):
        unit = (support.REPO / "root/etc/systemd/system/mars-secureboot@.service").read_text()
        minutes = int(unit.split("TimeoutStartSec=", 1)[1].split("min", 1)[0])
        self.assertGreaterEqual(minutes * 60 - secureboot.SERVICE_WITHIN_SECONDS, 20)
        self.assertLess(secureboot.ASK_WITHIN_SECONDS + 3 * secureboot.SBCTL_WITHIN_SECONDS,
                        secureboot.SERVICE_WITHIN_SECONDS)

    def test_the_ask_counts_against_the_same_deadline(self):
        def slow_ask():
            self.now += secureboot.SERVICE_WITHIN_SECONDS - secureboot.SBCTL_WITHIN_SECONDS
        self.during_ask = slow_ask
        self.assertEqual(self.asked("enroll\n"), secureboot.SBCTL_SLOW)
        self.assertEqual(self.changes(), [])


class Lock(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def test_a_second_enroll_is_refused_before_its_ask_while_one_holds_the_lock(self):
        with open(self.lock, "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            self.assertEqual(self.asked("enroll\n"), secureboot.BUSY)
        self.assertEqual(self.commands.given("pkcheck"), [])
        self.assertEqual(self.sbctl_runs(), [])
        self.assertEqual(self.asked("enroll\n"), "ok")

    def test_a_second_enroll_once_the_keys_are_in_finishes_rather_than_answering_ok_unasked(self):
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.image.write_bytes(UNSIGNED)
        self.commands.argvs.clear()
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(len(self.commands.given("pkcheck")), 1)
        self.assertEqual(self.signs(), [str(self.image)])
        self.assertEqual(self.enrolments(), [])

    def test_the_lock_is_held_through_the_ask(self):
        seen = []

        def try_lock():
            with open(self.lock, "w") as other:
                try:
                    fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    seen.append("free")
                except BlockingIOError:
                    seen.append("held")
        self.during_ask = try_lock
        self.asked("enroll\n")
        self.assertEqual(seen, ["held"])

    def test_status_never_takes_the_lock(self):
        with open(self.lock, "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            self.assertTrue(self.asked("status\n").startswith("ok "))


class Writes(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def test_each_signed_file_is_synced_before_its_rename_and_its_folder_after(self):
        events = []
        real_fsync, real_replace = os.fsync, os.replace

        def fsync(fd):
            events.append(("fsync", os.readlink(f"/proc/self/fd/{fd}")))
            return real_fsync(fd)

        def replace(source, target):
            events.append(("replace", os.fspath(target)))
            return real_replace(source, target)
        with mock.patch.object(secureboot.os, "fsync", fsync), mock.patch.object(secureboot.os, "replace", replace):
            self.assertEqual(self.asked("enroll\n"), "ok")
        image = str(self.image)
        at = events.index(("replace", image))
        self.assertEqual(events[at - 1], ("fsync", image + secureboot.BESIDE))
        self.assertEqual(events[at + 1], ("fsync", str(self.image.parent)))
        self.assertIn(("replace", str(self.enrolled_in)), events)

    def test_an_enrolment_whose_boot_id_cant_be_kept_is_still_ok(self):
        shutil.rmtree(self.enrolled_in.parent)
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertIn("keeping this boot's id", said.getvalue())
        self.assertEqual(self.enrolments(), [["enroll-keys", "--microsoft"]])
        self.assertEqual(self.status()["enrolled"], "earlier")


class Served(SecureBootCase):
    def served(self, request: bytes) -> str:
        ours, theirs = socket.socketpair()
        self.addCleanup(theirs.close)
        self.addCleanup(ours.close)
        theirs.sendall(request)
        stdin = io.TextIOWrapper(ours.makefile("rb"), encoding="ascii")
        stdout = io.TextIOWrapper(ours.makefile("wb", buffering=0), encoding="utf-8", write_through=True)
        self.addCleanup(stdin.close)
        self.addCleanup(stdout.close)
        with mock.patch.object(sys, "stdin", stdin), mock.patch.object(sys, "stdout", stdout):
            self.assertEqual(secureboot.main(["serve"]), 0)
        theirs.settimeout(5)
        return theirs.recv(4096).decode()

    def test_status_through_a_connection(self):
        self.make_keys()
        self.image.write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        told = self.served(b"status\n")
        self.assertEqual(json.loads(told.removeprefix("ok ")),
                         {"image": True, "enrolled": "no", "other_os": False, "sbctl": True,
                          "finished": False, "fwupd": False})
        self.assertTrue(told.endswith("\n"))

    def test_enroll_through_a_connection_asks_polkit_about_the_peer(self):
        self.firmware(True)
        self.assertEqual(self.served(b"enroll\n"), "ok\n")
        self.assertEqual(self.commands.given("pkcheck", "--action-id", secureboot.ENROLL), [None])
        pkcheck = next(argv for argv in self.commands.argvs if argv[0] == "pkcheck")
        self.assertTrue(pkcheck[pkcheck.index("--process") + 1].startswith(f"{os.getpid()},"))

    def test_a_failure_of_the_system_is_still_answered_through_the_connection(self):
        self.make_keys()
        self.firmware(True)
        with mock.patch.object(secureboot, "LOCK", str(Path(self.tmp.name) / "gone/lock")):
            self.assertEqual(self.served(b"enroll\n"), "failed: No such file or directory\n")

    def test_the_deadline_starts_before_the_request_is_read(self):
        self.firmware(True)
        real_request = secureboot.serve.__globals__["request"]

        def slow_request(*args):
            self.now += secureboot.SERVICE_WITHIN_SECONDS
            return real_request(*args)
        with mock.patch.dict(secureboot.serve.__globals__, request=slow_request):
            self.assertEqual(self.served(b"enroll\n"), secureboot.SBCTL_SLOW + "\n")

    def test_a_long_or_unknown_line_is_refused(self):
        self.assertEqual(self.served(b"enroll" + b"x" * 64 + b"\n"), secureboot.NOT_A_REQUEST + "\n")
        self.assertEqual(self.commands.argvs, [])


class ImmutableFlag(SecureBootCase):
    def test_the_key_variables_lose_their_immutable_flag_and_others_are_untouched(self):
        for name in (secureboot.PLATFORM_KEY, f"db-{secureboot.IMAGE_SECURITY}"):
            (self.efivars / name).write_bytes(ATTRIBUTES)
        flags = {}
        cleared = []

        def ioctl(fd, request, value, mutate=False):
            name = os.readlink(f"/proc/self/fd/{fd}").rpartition("/")[2]
            if request == secureboot.FS_IOC_GETFLAGS:
                value[0] = flags.get(name, secureboot.FS_IMMUTABLE_FL | 0x80)
            else:
                cleared.append((name, value[0]))
            return 0
        flags[f"db-{secureboot.IMAGE_SECURITY}"] = 0x80
        with mock.patch.object(secureboot.fcntl, "ioctl", ioctl):
            secureboot.clear_immutable()
        self.assertEqual(cleared, [(secureboot.PLATFORM_KEY, 0x80)])

    def test_a_flag_the_kernel_wont_change_is_left_for_sbctl_to_name(self):
        self.make_keys()
        self.firmware(True)
        self.sign_all()
        (self.efivars / secureboot.PLATFORM_KEY).write_bytes(ATTRIBUTES)
        self.enrol_code = 1
        self.enrol_words = "✗ PK is immutable\n"

        def refused(fd, request, value, mutate=False):
            raise OSError("not supported")
        with mock.patch.object(secureboot.fcntl, "ioctl", refused):
            self.assertEqual(self.asked("enroll\n"), "failed: PK is immutable")
        self.assertEqual(self.enrolments(), [["enroll-keys", "--microsoft"]])

    def test_dbx_keeps_its_flag_as_enroll_keys_never_writes_it(self):
        dbx = f"dbx-{secureboot.IMAGE_SECURITY}"
        (self.efivars / dbx).write_bytes(ATTRIBUTES)
        touched = []

        def ioctl(fd, request, value, mutate=False):
            touched.append(os.readlink(f"/proc/self/fd/{fd}").rpartition("/")[2])
            value[0] = secureboot.FS_IMMUTABLE_FL
            return 0
        with mock.patch.object(secureboot.fcntl, "ioctl", ioctl):
            secureboot.clear_immutable()
        self.assertEqual(touched, [])


class Completeness(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()

    def test_finished_is_told_only_with_our_keys_in_and_every_file_signed_and_listed(self):
        self.sign_all()
        self.register_all()
        self.firmware(True)
        self.assertFalse(self.status()["finished"])
        self.firmware(False, OWN_CERTIFICATE)
        self.assertTrue(self.status()["finished"])
        self.image.write_bytes(UNSIGNED)
        self.assertFalse(self.status()["finished"])
        self.sign_all()
        self.files_db.write_text("{}")
        self.assertFalse(self.status()["finished"])

    def test_an_unsigned_undo_copy_leaves_it_unfinished(self):
        self.sign_all()
        self.register_all()
        self.firmware(False, OWN_CERTIFICATE)
        self.undo_images.mkdir(parents=True)
        (self.undo_images / "3.efi").write_bytes(UNSIGNED)
        self.assertFalse(self.status()["finished"])


class FwupdLoader(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.fwupd.parent.mkdir(parents=True)
        self.fwupd.write_bytes(UNSIGNED)

    def fwupd_listing(self):
        return {str(self.fwupd): {"file": str(self.fwupd), "output_file": str(self.fwupd_signed)}}

    def everything_registered(self):
        return {**self.all_registered(), **self.fwupd_listing()}

    def keys_in_and_boot_files_done(self):
        self.firmware(False, OWN_CERTIFICATE)
        self.sign_all()
        self.register_all()

    def test_turning_on_signs_fwupds_loader_to_its_signed_copy_and_lists_it(self):
        self.firmware(True)
        self.assertEqual(self.asked("enroll\n"), "ok")
        runs = self.sbctl_runs()
        self.assertEqual(runs[runs.index(["enroll-keys", "--microsoft"]) + 1:],
                         [["sign", "-o", f"{self.fwupd_signed}{secureboot.BESIDE}", str(self.fwupd)]])
        self.assertTrue(is_signed(self.fwupd_signed))
        self.assertEqual(self.fwupd.read_bytes(), UNSIGNED)
        self.assertEqual(self.registered(), self.everything_registered())
        told = self.status()
        self.assertEqual((told["finished"], told["fwupd"]), (True, True))

    def test_a_loader_that_wont_sign_never_stops_the_keys_going_in_and_says_why_after(self):
        self.firmware(True)
        self.wont_sign = {str(self.fwupd)}
        told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.FIRMWARE_UPDATES + "sbctl stopped without saying why")
        self.assertFalse(told.startswith(secureboot.KEYS_IN))
        self.assertEqual(len(self.enrolments()), 1)
        self.assertEqual(self.signs().count(str(self.fwupd)), 1)
        self.assertTrue(all(is_signed(path) for path in self.all_boot_files()))
        self.assertFalse(self.fwupd_signed.exists())
        self.assertEqual(self.registered(), self.everything_registered())
        status = self.status()
        self.assertEqual((status["finished"], status["fwupd"]), (True, False))
        self.assertFalse(self.pacman_lock.exists())

    def test_no_time_left_for_fwupds_loader_still_lets_the_keys_in(self):
        self.firmware(True)
        real = secureboot.sbctl

        def slow_for_fwupd(args, ends):
            if args[-1] == str(self.fwupd):
                raise subprocess.TimeoutExpired(["sbctl", *args], 0)
            return real(args, ends)
        with mock.patch.object(secureboot, "sbctl", slow_for_fwupd):
            told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.FIRMWARE_UPDATES + "sbctl took too long")
        self.assertEqual(len(self.enrolments()), 1)

    def test_a_slow_sign_of_fwupds_loader_never_takes_enroll_keys_time(self):
        self.firmware(True)
        real = self.signing

        def slow_for_fwupd(argv):
            if argv[-1] == str(self.fwupd):
                self.now += secureboot.SERVICE_WITHIN_SECONDS - secureboot.SBCTL_WITHIN_SECONDS
            return real(argv)
        self.commands.answers[("sbctl", "sign")] = (slow_for_fwupd, "")
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(len(self.enrolments()), 1)
        self.assertTrue(is_signed(self.fwupd_signed))

    def test_boot_files_left_unsigned_are_told_before_fwupds_loader(self):
        self.keys_in_and_boot_files_done()
        self.image.write_bytes(UNSIGNED)
        self.wont_sign = {str(self.image), str(self.fwupd)}
        with contextlib.redirect_stderr(io.StringIO()):
            told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.keys_in_unsigned([str(self.image)]))
        self.assertNotIn(str(self.fwupd), self.signs())

    def test_keys_in_before_fwupd_came_are_finished_for_it_with_one_try_again(self):
        self.keys_in_and_boot_files_done()
        told = self.status()
        self.assertEqual((told["finished"], told["fwupd"]), (True, False))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.commands.given("pkcheck", "--action-id", secureboot.ENROLL), [None])
        self.assertEqual(self.changes(), [["sign", "-o", f"{self.fwupd_signed}{secureboot.BESIDE}",
                                           str(self.fwupd)]])
        self.assertEqual(self.registered(), self.everything_registered())
        self.assertTrue(self.status()["fwupd"])

    def test_a_try_again_that_still_cant_sign_it_says_so_and_never_that_the_keys_went_in(self):
        self.keys_in_and_boot_files_done()
        self.wont_sign = {str(self.fwupd)}
        self.commands.answers[("sbctl", "sign")] = (self.signing, lambda argv: "✗ couldn't read the file")
        told = self.asked("enroll\n")
        self.assertEqual(told, "failed: firmware updates: couldn't read the file")
        self.assertFalse(told.startswith(secureboot.KEYS_IN))
        self.assertEqual(self.registered(), self.everything_registered())

    def test_a_refusal_with_only_fwupds_loader_left_is_said_as_one_of_firmware_updates(self):
        self.keys_in_and_boot_files_done()
        self.pacman_lock.write_text("")
        self.assertEqual(self.asked("enroll\n"),
                         secureboot.FIRMWARE_UPDATES + secureboot.UPDATING.removeprefix("refused: "))
        self.pacman_lock.unlink()
        self.authorized = False
        self.assertEqual(self.asked("enroll\n"), "denied")

    def test_a_refusal_before_the_keys_are_in_stays_a_secure_boot_one(self):
        self.firmware(True)
        self.pacman_lock.write_text("")
        self.assertEqual(self.asked("enroll\n"), secureboot.UPDATING)

    def test_a_boot_file_unsigned_since_stays_a_keys_in_failure(self):
        self.keys_in_and_boot_files_done()

        def image_unsigned_meanwhile():
            self.image.write_bytes(UNSIGNED)
        self.during_ask = image_unsigned_meanwhile
        self.wont_sign = {str(self.image)}
        with contextlib.redirect_stderr(io.StringIO()):
            told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.keys_in_unsigned([str(self.image)]))

    def test_a_signed_loader_files_db_wont_take_says_so(self):
        self.keys_in_and_boot_files_done()
        real = secureboot.registered

        def full_disk(files, files_db):
            return f"{files_db}: No space left on device" if files == secureboot.fwupd_loader() else real(files, files_db)
        with mock.patch.object(secureboot, "registered", full_disk):
            told = self.asked("enroll\n")
        self.assertEqual(told, secureboot.FIRMWARE_UPDATES + f"{self.files_db}: No space left on device")
        self.assertTrue(is_signed(self.fwupd_signed))

    def test_a_sign_that_says_it_worked_but_left_it_unsigned_says_so(self):
        self.keys_in_and_boot_files_done()

        def signed_by_another_key(argv):
            output = argv[argv.index("-o") + 1]
            Path(output).write_bytes(signed_pe(Path(argv[-1]).read_bytes(), VENDOR_CERTIFICATE))
            return 0
        self.commands.answers[("sbctl", "sign")] = (signed_by_another_key, "")
        self.assertEqual(self.asked("enroll\n"),
                         secureboot.FIRMWARE_UPDATES + secureboot.FWUPD_UNSIGNED)

    def test_everything_fwupds_loader_included_done_is_ok_without_asking(self):
        self.keys_in_and_boot_files_done()
        self.fwupd_signed.write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.files_db.write_text(json.dumps(self.everything_registered()))
        self.assertTrue(self.status()["fwupd"])
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.commands.argvs, [])

    def test_a_signed_copy_another_key_signed_is_signed_again(self):
        self.keys_in_and_boot_files_done()
        self.fwupd_signed.write_bytes(signed_pe(UNSIGNED, VENDOR_CERTIFICATE))
        self.files_db.write_text(json.dumps(self.everything_registered()))
        self.assertFalse(self.status()["fwupd"])
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertTrue(is_signed(self.fwupd_signed))

    def test_a_signed_copy_files_db_doesnt_list_is_unfinished_for_firmware_updates_only(self):
        self.keys_in_and_boot_files_done()
        self.fwupd_signed.write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        told = self.status()
        self.assertEqual((told["finished"], told["fwupd"]), (True, False))
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.changes(), [])
        self.assertEqual(self.registered(), self.everything_registered())

    def test_an_unreadable_files_db_leaves_fwupd_unfinished(self):
        self.keys_in_and_boot_files_done()
        self.fwupd_signed.write_bytes(signed_pe(UNSIGNED, DB_CERTIFICATE))
        self.files_db.write_text("{not json")
        self.assertFalse(self.status()["fwupd"])

    def test_without_fwupd_installed_nothing_of_it_is_signed_listed_or_waited_for(self):
        self.fwupd.unlink()
        self.firmware(True)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertNotIn(str(self.fwupd), self.signs())
        self.assertEqual(self.registered(), self.all_registered())
        self.assertTrue(self.status()["fwupd"])

    def test_fwupds_unsigned_copy_on_the_esp_never_stops_turning_on(self):
        on_esp = self.esp / "EFI/systemd/fwupdx64.efi"
        on_esp.write_bytes(UNSIGNED)
        self.firmware(True)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertNotIn(str(on_esp), self.signs())

    def test_not_enrolled_says_nothing_of_fwupd(self):
        self.firmware(True)
        self.assertFalse(self.status()["fwupd"])
        self.assertEqual(self.sbctl_runs(), [])


class WithoutSbctl(SecureBootCase):
    def setUp(self):
        super().setUp()
        which = mock.patch.object(shutil, "which", lambda name: None)
        which.start()
        self.addCleanup(which.stop)
        self.make_keys()

    def test_status_still_answers_and_says_sbctl_is_missing(self):
        self.sign_all()
        self.register_all()
        self.firmware(False, OWN_CERTIFICATE)
        self.assertEqual(self.status(), {"image": True, "enrolled": "earlier", "other_os": False,
                                         "sbctl": False, "finished": True, "fwupd": True})

    def test_enroll_is_refused_and_asks_nothing(self):
        self.firmware(True)
        self.assertEqual(self.asked("enroll\n"), secureboot.NOT_INSTALLED)
        self.assertEqual(self.commands.argvs, [])


class UndoPoints(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)
        self.points = Path(self.tmp.name) / "mars-boot/points"
        self.points.mkdir(parents=True)

    def point(self, number: int, ready: bool):
        (self.points / str(number)).write_text("uuid\twhen\n")
        conf = Path(f"{secureboot.SNAPSHOTS}/{number}/snapshot{secureboot.SBCTL_CONF}")
        conf.parent.mkdir(parents=True)
        if ready:
            conf.write_text("keydir: /var/lib/mars-boot/sbctl/keys\n")

    def test_a_kept_undo_point_without_sbctls_settings_refuses_before_any_ask(self):
        self.point(7, True)
        self.point(8, False)
        self.assertEqual(self.asked("enroll\n"), secureboot.UNDO_BEFORE_READY)
        self.assertEqual(self.commands.argvs, [])

    def test_a_kept_undo_point_whose_snapshot_is_gone_refuses_too(self):
        (self.points / "9").write_text("uuid\twhen\n")
        self.assertEqual(self.asked("enroll\n"), secureboot.UNDO_BEFORE_READY)

    def test_undo_points_that_all_hold_sbctls_settings_dont_stop_it(self):
        self.point(7, True)
        (self.points / "notes").write_text("")
        self.assertEqual(self.asked("enroll\n"), "ok")

    def test_an_undo_point_made_during_the_ask_is_still_caught(self):
        self.during_ask = lambda: self.point(8, False)
        self.assertEqual(self.asked("enroll\n"), secureboot.UNDO_BEFORE_READY)
        self.assertEqual(self.changes(), [])

    def test_finishing_with_the_keys_in_is_never_stopped_by_an_undo_point(self):
        self.point(8, False)
        self.firmware(False, OWN_CERTIFICATE)
        self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertEqual(self.enrolments(), [])

    def test_the_unit_mounts_and_can_read_the_snapshots(self):
        unit = (support.REPO / "root/etc/systemd/system/mars-secureboot@.service").read_text()
        mounts = next(line for line in unit.splitlines() if line.startswith("RequiresMountsFor="))
        self.assertIn("/.snapshots", mounts.partition("=")[2].split())
        self.assertIn("CAP_DAC_READ_SEARCH", unit)
        helper = (support.HELPERS / "secureboot").read_text()
        self.assertIn('SNAPSHOTS = "/.snapshots"\n', helper)
        self.assertIn('UNDO_POINTS = "/var/lib/mars-boot/points"\n', helper)


class BesideWindows(SecureBootCase):
    """Mars shares Windows' ESP: its images and entries are on a partition of its own."""

    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)
        self.boot = Path(self.tmp.name) / "boot"
        self.image = self.boot / "EFI/mars/mars.efi"
        for path in (self.image, self.boot / "EFI/mars/undo-7.efi"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(UNSIGNED)
        self.entry("mars.conf", "title Mars\nuki /EFI/mars/mars.efi\n")
        shutil.rmtree(self.esp / "EFI/mars")
        self.windows = self.esp / "EFI/Microsoft/Boot/bootmgfw.efi"
        self.windows.parent.mkdir(parents=True)
        self.windows.write_bytes(pe(2048))
        self.loaders[1].write_bytes(pe(2048))
        for name, value in (("BOOT", str(self.boot)), ("IMAGE", str(self.image))):
            patcher = mock.patch.object(secureboot, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def entry(self, name: str, text: str) -> None:
        path = self.boot / "loader/entries" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def test_the_partition_is_the_one_fstab_mounts_beside_the_esp(self):
        fstab = Path(self.tmp.name) / "fstab"
        both = "PARTUUID=a\t/efi\tvfat\tumask=0077\t0 2\nPARTUUID=b\t/boot\tvfat\tumask=0077\t0 2\n"
        for text, found in ((both, "/boot"), (both.splitlines()[0], "/efi"), (both.splitlines()[1], "/efi"),
                            (both.replace("PARTUUID=b", "#PARTUUID=b"), "/efi"), ("\nshort\n", "/efi")):
            with self.subTest(text=text), mock.patch.object(secureboot, "ESP", "/efi"):
                fstab.write_text(text)
                self.assertEqual(secureboot.boot_partition(str(fstab)), found)
        with mock.patch.object(secureboot, "ESP", "/efi"):
            self.assertEqual(secureboot.boot_partition(str(fstab) + ".gone"), "/efi")

    def test_mars_files_on_both_partitions_are_signed_and_windows_left_alone(self):
        self.assertTrue(secureboot.status()["image"] and secureboot.status()["other_os"])
        theirs = self.windows.read_bytes(), self.loaders[1].read_bytes()
        self.assertEqual(self.asked("enroll\n"), "ok")
        for path in (self.image, self.boot / "EFI/mars/undo-7.efi", self.loaders[0], self.signed_copy):
            self.assertNotEqual(path.read_bytes(), UNSIGNED, path)
        self.assertEqual((self.windows.read_bytes(), self.loaders[1].read_bytes()), theirs)
        self.assertEqual(set(json.loads(self.files_db.read_text())) - {str(self.fwupd)},
                         {str(self.image), str(self.loaders[0]), str(self.systemd_boot)})

    def test_an_unsigned_entry_on_either_partition_is_refused_by_name(self):
        for root in (self.boot, self.esp):
            with self.subTest(root=root):
                other, entry = root / "other.efi", root / "loader/entries/other.conf"
                entry.parent.mkdir(parents=True, exist_ok=True)
                other.write_bytes(pe(0))
                entry.write_text("title Other\nefi /other.efi\n")
                self.assertEqual(self.asked("enroll\n"),
                                 'refused: "Other" in the boot menu starts other.efi, which isn\'t signed, '
                                 "so it wouldn't start with Secure Boot on")
                other.unlink()
                entry.unlink()

    def test_the_unit_mounts_and_may_write_both(self):
        unit = (support.REPO / "root/etc/systemd/system/mars-secureboot@.service").read_text()
        lines = dict(line.split("=", 1) for line in unit.splitlines()
                     if line.startswith(("RequiresMountsFor=", "ReadWritePaths=")))
        self.assertLessEqual({"/efi", "/boot"}, set(lines["RequiresMountsFor"].split()))
        self.assertLessEqual({"-/efi", "-/boot"}, set(lines["ReadWritePaths"].split()))


class LateChecks(SecureBootCase):
    def setUp(self):
        super().setUp()
        self.make_keys()
        self.firmware(True)

    def test_what_changed_while_pacmans_lock_was_taken_is_checked_before_any_write(self):
        grub = self.esp / "EFI/ubuntu/grubx64.efi"
        real_held = secureboot.pacman_held

        @contextlib.contextmanager
        def held_then_changed():
            with real_held() as held:
                grub.parent.mkdir(parents=True)
                grub.write_bytes(pe(0))
                yield held
        with mock.patch.object(secureboot, "pacman_held", held_then_changed):
            told = self.asked("enroll\n")
        self.assertEqual(told, "refused: EFI/ubuntu/grubx64.efi has no signature, so it wouldn't "
                               "start with Secure Boot on")
        self.assertEqual(self.changes(), [])
        self.assertFalse(self.pacman_lock.exists())

    def test_setup_mode_left_while_pacmans_lock_was_taken_is_refused(self):
        real_held = secureboot.pacman_held

        @contextlib.contextmanager
        def held_then_left():
            with real_held() as held:
                self.firmware(False)
                yield held
        with mock.patch.object(secureboot, "pacman_held", held_then_left):
            self.assertEqual(self.asked("enroll\n"), secureboot.NOT_SETUP_MODE)
        self.assertEqual(self.changes(), [])

    def test_enroll_keys_failing_after_the_keys_went_in_counts_as_in(self):
        def in_then_failed(argv):
            self.enrolling(argv)
            return 1
        self.commands.answers[("sbctl", "enroll-keys")] = (in_then_failed, "✗ couldn't write KEK\n")
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertIn("couldn't write KEK", said.getvalue())
        self.assertEqual(self.status()["enrolled"], "this_boot")
        self.assertTrue(self.status()["finished"])

    def test_enroll_keys_failing_after_the_keys_went_in_still_finishes_the_files(self):
        def in_then_lost(argv):
            self.enrolling(argv)
            self.image.write_bytes(UNSIGNED)
            return 1
        self.commands.answers[("sbctl", "enroll-keys")] = (in_then_lost, "")
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(self.asked("enroll\n"), "ok")
        self.assertTrue(is_signed(self.image))
        self.assertEqual(self.signs()[-1], str(self.image))


class HalfMadeKeys(SecureBootCase):
    def test_keys_sbctl_says_exist_but_arent_all_there_name_their_folder(self):
        self.firmware(True)
        (self.keys / "PK").mkdir(parents=True)
        (self.keys / "PK/PK.key").write_text("key\n")
        self.commands.answers[("sbctl", "create-keys")] = (
            0, "✓ Secure boot keys have already been created!\n")
        self.assertEqual(self.asked("enroll\n"), secureboot.HALF_MADE_KEYS.format(self.keys))
        self.assertTrue(secureboot.HALF_MADE_KEYS.startswith("failed: "))
        self.assertEqual(self.changes(), [["create-keys"]])


class RunWhole(unittest.TestCase):
    def test_a_child_that_outlasts_its_time_is_killed_with_its_subshells(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        pid_file = Path(tmp.name) / "pid"
        script = f"( echo $BASHPID >{pid_file}.new; mv {pid_file}.new {pid_file}; sleep 60 ) & wait"
        with self.assertRaises(subprocess.TimeoutExpired):
            secureboot.run_whole(["/bin/bash", "-c", script], 3)
        if not pid_file.exists():
            self.skipTest("the subshell didn't start within its time")
        pid = int(pid_file.read_text())
        with self.assertRaises(ProcessLookupError):
            for _ in range(50):
                os.kill(pid, 0)
                time.sleep(0.02)

    def test_its_words_and_code_come_back(self):
        said = secureboot.run_whole(["/bin/sh", "-c", "echo out; echo err >&2; exit 3"], 10)
        self.assertEqual((said.returncode, said.stdout, said.stderr), (3, "out\n", "err\n"))


if __name__ == "__main__":
    unittest.main()
