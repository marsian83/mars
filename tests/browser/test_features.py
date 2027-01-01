"""The browser features of the startup hook (mars/.local/share/mars/browser/features), in a real
Zen. Run with tests/browser/run."""

import json
import socket
import subprocess
import time
import unittest
from pathlib import Path

from desktop import SCREEN, ZEN, Desktop
from marionette import eventually

LONG = "<body style='margin:0;height:20000px;background:linear-gradient(#dde,#456)'><h1>A long page</h1>"
TOUCHPAD_PULL = "f -300 400 40 1"
# time enough for a reload that shouldn't have been
RELOADS = 1
# how long a page has to rest at its top before a pull counts, and a little more
RESTED = 1

OPEN_PLAYER = """
    const video = document.querySelector("video");
    const toggle = new window.CustomEvent("MozTogglePictureInPicture",
        { bubbles: true, detail: { reason: "UrlBar" } });
    window.windowUtils.dispatchEventToChromeOnly(video, toggle);
"""
# done once the page has drawn it: scrolling it hasn't drawn is scrolling it was never told of
SCROLL = """
    window.scrollTo(0, arguments[0]);
    await new Promise(drawn => window.requestAnimationFrame(() => window.requestAnimationFrame(drawn)));
"""
PLAYER = 'const player = Services.wm.getMostRecentWindow("Toolkit:PictureInPicture");'


APPLY_CHOICES = """
    const { applyFeatureChoices } = ChromeUtils.importESModule("resource://mars/features.sys.mjs");
    const file = Cc["@mozilla.org/file/local;1"].createInstance(Ci.nsIFile);
    file.initWithPath(arguments[0]);
    applyFeatureChoices(file);
"""


def setUpModule():
    global desktop, browser
    desktop = Desktop()
    unittest.addModuleCleanup(desktop.close)
    browser = desktop.browser


def close_players(desktop):
    desktop.browser.browser(
        'for (const player of Services.wm.getEnumerator("Toolkit:PictureInPicture")) player.close();'
    )
    eventually(lambda: not desktop.players(), "the player closed")


def open_player(desktop, source):
    browser = desktop.browser
    browser.open(desktop.page("video.html", "<video muted loop width=900></video>"))
    if source == "stalled":
        browser.page("document.querySelector('video').src = '/stalled.webm';")
    else:
        browser.page(f"const v = document.querySelector('video'); v.src = '/{source}.webm'; await v.play();")
    browser.page(OPEN_PLAYER)
    (player,) = eventually(desktop.players, "a player opened")
    return player


CATCH_NOTICES = """
    globalThis.marsNotices = [];
    const factory = { createInstance: () => ({
        QueryInterface: ChromeUtils.generateQI(["nsIAlertsService"]),
        showAlert: (notice, heard) => marsNotices.push({ notice, heard }),
    }) };
    Components.manager.QueryInterface(Ci.nsIComponentRegistrar).registerFactory(
        Services.uuid.generateUUID(), "", "@mozilla.org/alerts-service;1", factory);
"""


def notices():
    """What the notifications said since CATCH_NOTICES: title, words and buttons."""
    return browser.browser("""
        return marsNotices.map(({ notice }) => [notice.title, notice.text, notice.actions.map(({ title }) => title)]);
    """)


def click_notice(button=None):
    """The newest one's button of that title, or its words."""
    browser.browser(
        """
        const { notice, heard } = marsNotices.at(-1);
        const button = notice.actions.find(({ title }) => title === arguments[0]) ?? null;
        (heard.observe ?? heard).call(heard, button, "alertclickcallback", "");
        """,
        button,
    )


def middle_of(selector):
    return browser.page(
        "const box = document.querySelector(arguments[0]).getBoundingClientRect();"
        "return [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)];",
        selector,
    )


def over_page(selector):
    return browser.browser(
        "return Boolean(gBrowser.selectedBrowser.closest('.browserStack').querySelector(arguments[0]));", selector
    )


class Hook(unittest.TestCase):
    """What the features said while they started, and their switches."""

    def test_no_feature_failed_to_start(self):
        said = browser.browser("""
            const said = Cc["@mozilla.org/consoleAPI-storage;1"].getService(Ci.nsIConsoleAPIStorage);
            return said.getEvents().map(event => event.arguments.map(String).join(" "));
        """)
        self.assertEqual([line for line in said if "Mars feature" in line or "resource://mars" in line], [])

    def test_switches_work_in_a_running_browser(self):
        choices = desktop.home / ".config/mars/theme/browser-features.json"
        choices.parent.mkdir(parents=True, exist_ok=True)
        browser.open(desktop.page("switched.html", LONG))
        choices.write_text(json.dumps({"scroll_to_top": False, "send_to_device": False}))
        browser.browser(APPLY_CHOICES, str(choices))
        browser.page(SCROLL, 9000)
        browser.page(SCROLL, 8000)
        time.sleep(0.5)
        self.assertFalse(over_page(".mars-scroll-to-top"))
        choices.write_text("{}")
        browser.browser(APPLY_CHOICES, str(choices))
        browser.page(SCROLL, 9000)
        browser.page(SCROLL, 8000)
        eventually(lambda: over_page(".mars-scroll-to-top"), "the button came back with its switch")


    def test_what_went_wrong_can_be_asked_for(self):
        browser.browser("console.error('Mars feature test:', new Error('it broke'));")
        with socket.socket(socket.AF_UNIX) as asked:
            asked.connect(str(next((desktop.runtime / "mars-browser/zen").iterdir())))
            asked.sendall(b"log\n")
            said = json.loads(asked.makefile().readline())["said"]
        self.assertIn("it broke", said[-1])


class PictureInPicture(unittest.TestCase):
    def setUp(self):
        desktop.state.unlink(missing_ok=True)

    def tearDown(self):
        close_players(desktop)

    def play(self, source):
        return open_player(desktop, source)

    def assertShape(self, player, width, height):
        got_width, got_height = player["size"]
        self.assertAlmostEqual(got_width, width, delta=2)
        self.assertAlmostEqual(got_height, height, delta=2)

    def test_a_wide_video_gets_its_own_shape(self):
        player = self.play("wide")
        self.assertShape(player, 576, 324)
        self.assertEqual(player["at"], [SCREEN[0] - 576 - 40, 40])
        desktop.shot("player-wide")

    def test_a_tall_video_gets_its_own_shape(self):
        self.assertShape(self.play("tall"), 273, 486)

    def test_a_video_still_loading_gets_a_usual_player_that_then_follows_it(self):
        browser.browser("""
            for (const [name, value] of Object.entries({ left: 900, top: 100, width: 600, height: 338 })) {
                Services.xulStore.setValue(
                    "chrome://global/content/pictureinpicture/player.xhtml", "picture-in-picture", name, value);
            }
        """)
        self.assertShape(self.play("stalled"), 576, 324)
        browser.page("const v = document.querySelector('video'); v.src = '/tall.webm'; await v.play();")
        eventually(lambda: desktop.players()[0]["size"][0] < 300, "the player took the new video's shape")
        self.assertShape(desktop.players()[0], 273, 486)

    def test_it_comes_back_where_and_as_big_as_it_was_left(self):
        self.play("wide")
        desktop.rig(
            "h", "eval",
            "for _, w in ipairs(hl.get_windows()) do if w.title:find('icture') then "
            "hl.dispatch(hl.dsp.window.resize({ window = w, x = 800, y = 450 })) "
            "hl.dispatch(hl.dsp.window.move({ window = w, x = 25, y = 600 })) end end",
        )  # fmt: skip
        self.tearDown()
        player = self.play("wide")
        self.assertShape(player, 800, 450)
        self.assertEqual(player["at"], [25, 600])

    def test_a_shortcut_someone_chose_puts_the_video_back(self):
        browser.browser("""
            const { CustomKeys } = ChromeUtils.importESModule(
                "moz-src:///browser/components/customkeys/CustomKeys.sys.mjs");
            CustomKeys.changeKey("key_togglePictureInPicture", { modifiers: "accel", key: "`" });
        """)
        self.play("wide")
        browser.browser(PLAYER + """
            const keys = Cc["@mozilla.org/text-input-processor;1"].createInstance(Ci.nsITextInputProcessor);
            keys.beginInputTransactionForTests(player);
            const ctrl = new player.KeyboardEvent("", { key: "Control", code: "ControlLeft" });
            const own = new player.KeyboardEvent("", { key: "`", code: "Backquote", keyCode: 192 });
            keys.keydown(ctrl); keys.keydown(own); keys.keyup(own); keys.keyup(ctrl);
        """)
        eventually(lambda: not desktop.players(), "the player closed")
        self.assertFalse(browser.page("return document.querySelector('video').isCloningElementVisually;"))

    def test_a_place_someone_chose_outlives_a_change_of_shape(self):
        self.play("wide")
        desktop.rig(
            "h", "eval",
            "for _, w in ipairs(hl.get_windows()) do if w.title == 'Picture-in-Picture' then "
            "hl.dispatch(hl.dsp.window.move({ window = w, x = 25, y = 30 })) end end",
        )  # fmt: skip
        browser.page("const v = document.querySelector('video'); v.src = '/tall.webm'; await v.play();")
        eventually(lambda: desktop.players()[0]["size"][0] < 300, "it took the new shape")
        close_players(desktop)
        self.assertEqual(self.play("wide")["at"], [25, 30])

    def test_opening_it_again_and_again_leaves_it_in_its_place(self):
        # numbers that aren't whole pixels, as they are on a screen scaled by 1.6
        desktop.state.write_text("left 0.0\nbottom 0.0\ngap_x 33.4\ngap_y 33.4\nwide 0.2537\ntall 0.45\n")
        places = []
        for _ in range(4):
            places.append(self.play("wide")["at"])
            close_players(desktop)
        self.assertEqual(places, places[:1] * 4)

    def test_left_in_the_middle_it_opens_in_the_corner(self):
        desktop.state.write_text("left 0.0\nbottom 1.0\ngap_x 580.0\ngap_y 304.0\nwide 0.3\ntall 0.45\n")
        player = self.play("wide")
        self.assertEqual(player["at"], [SCREEN[0] - 576 - 40, SCREEN[1] - 324 - 40])

    def test_another_quality_of_the_same_video_leaves_the_player_alone(self):
        self.play("wide")
        desktop.rig(
            "h", "eval",
            "for _, w in ipairs(hl.get_windows()) do if w.title == 'Picture-in-Picture' then "
            "hl.dispatch(hl.dsp.window.move({ window = w, x = 601, y = 403 })) end end",
        )  # fmt: skip
        before = desktop.players()[0]
        browser.page("const v = document.querySelector('video'); v.src = '/wide-small.webm'; await v.play();")
        time.sleep(0.7)
        after = desktop.players()[0]
        self.assertEqual([after["at"], after["size"]], [before["at"], before["size"]])

    def test_the_pages_picture_shows_until_the_video_plays(self):
        cover = PLAYER + """
            const cover = player.document.querySelector("canvas");
            return cover && [...cover.getContext("2d").getImageData(cover.width >> 1, cover.height >> 1, 1, 1).data];
        """
        over = "<div style='position:absolute;inset:0;background:url(/green.png) center/cover'></div>"
        for body in (
            "<video muted width=900 poster='/green.png' src='/wide.webm' preload=none></video>",
            "<div style='position:relative;width:900px;height:506px'>"
            f"<video muted width=900 src='/wide.webm' preload=none></video>{over}<button>play</button></div>",
        ):
            with self.subTest(body[:60]):
                browser.open(desktop.page("cued.html", body))
                browser.page(OPEN_PLAYER)
                eventually(desktop.players, "a player opened")
                red, green, blue, _ = browser.until(cover, what="the picture came")
                self.assertTrue(green > 100 and red + blue < 10, (red, green, blue))
                desktop.shot("player-cued")
                browser.page("await document.querySelector('video').play();")
                eventually(lambda: not browser.browser(cover), "the picture left")
                close_players(desktop)

    def test_a_new_shape_in_full_screen_waits_for_its_end(self):
        self.play("wide")

        # by Hyprland: the rig refuses a window that asks for it
        def fill():
            desktop.rig(
                "h", "eval",
                "for _, w in ipairs(hl.get_windows()) do if w.title == 'Picture-in-Picture' then "
                "hl.dispatch(hl.dsp.window.fullscreen({ window = w })) end end",
            )  # fmt: skip

        fill()
        eventually(lambda: desktop.players()[0]["size"] == list(SCREEN), "the player filled the screen")
        browser.page("const v = document.querySelector('video'); v.src = '/tall.webm'; await v.play();")
        time.sleep(0.5)
        self.assertEqual(desktop.players()[0]["size"], list(SCREEN))
        fill()
        eventually(lambda: desktop.players()[0]["size"][0] < 300, "it took the new shape")
        self.assertShape(desktop.players()[0], 273, 486)

    def test_a_player_in_another_language(self):
        german = Desktop(**{"intl.locale.requested": "de"})
        self.addCleanup(german.close)
        self.assertEqual(german.browser.browser("return Services.locale.appLocaleAsBCP47;"), "de")
        player = open_player(german, "wide")
        self.assertTrue(player["floating"])
        self.assertShape(player, 576, 324)

    def test_a_window_with_the_words_in_its_title_is_no_player(self):
        title = "Picture-in-Picture API"
        browser.open(desktop.page("about.html", f"<script>document.title = '{title}'</script>"))
        (window,) = eventually(
            lambda: [w for w in desktop.windows() if w["title"].startswith(title)], "the window has the title"
        )
        self.assertFalse(window["pinned"] or window["floating"])

    def test_the_speed_panel_closes_once_the_pointer_has_left(self):
        self.play("wide")
        is_open = PLAYER + 'return !player.document.getElementById("playbackRateSettings").classList.contains("hide");'
        desktop.pointer(at=(1500, 200))
        browser.browser(PLAYER + 'player.document.getElementById("playbackRate").click();')
        self.assertTrue(browser.browser(is_open))
        desktop.shot("player-speed")
        time.sleep(1)
        self.assertTrue(browser.browser(is_open), "it stays while the pointer is on the player")
        desktop.pointer(at=(600, 800))
        eventually(lambda: not browser.browser(is_open), "the panel closed")


class SendToDevice(unittest.TestCase):
    BODY = """
        <a href="http://example.com/story?id=7&utm_source=news&fbclid=abc">a link</a>
        <img src="red planet.png"><p>Words to send</p>
    """

    def setUp(self):
        desktop.core.sent.clear()
        desktop.core.refusal = None
        self.url = desktop.page("things.html", self.BODY)
        browser.open(self.url)

    def items(self, selector, choose=None):
        """The labels Mars adds to the menu opened on selector; the one named choose is clicked."""
        spot = browser.page(
            "const box = document.querySelector(arguments[0]).getBoundingClientRect();"
            "return [Math.round(box.x + 8), Math.round(box.y + box.height / 2)];",
            selector,
        )
        browser.press("mouse", 2, spot)
        return browser.browser(
            """
            const popup = document.getElementById("contentAreaContextMenu");
            for (let tries = 0; popup.state !== "open" && tries < 100; tries++) {
                await new Promise(resolve => setTimeout(resolve, 50));
            }
            const items = [...popup.querySelectorAll("menuitem.mars-send-to-device, .mars-send-to-device menuitem, menu.mars-send-to-device")];
            const labels = items.map(item => item.getAttribute("label"));
            items.find(item => item.getAttribute("label") === arguments[0])?.doCommand();
            popup.hidePopup();
            return labels;
            """,
            choose,
        )

    def sent(self):
        (args,) = eventually(lambda: desktop.core.sent, "something was sent")
        return args

    def link(self, *names):
        desktop.core.link(*names)
        time.sleep(0.2)

    def test_nothing_while_no_device_is_linked(self):
        self.link()
        self.assertEqual(self.items("p"), [])

    def test_a_link_goes_without_its_trackers(self):
        self.link("Pixel")
        browser.until(
            """
            return Cc["@mozilla.org/url-query-string-stripper;1"].getService(Ci.nsIURLQueryStringStripper)
                .stripForCopyOrShare(Services.io.newURI("http://example.com/?fbclid=abc"));
            """,
            what="the browser has its list of trackers, a few seconds after it starts",
        )
        self.assertEqual(self.items("a", "Send Link to Pixel"), ["Send Link to Pixel"])
        icon = "return document.querySelector('.mars-send-to-device[image]').getAttribute('image');"
        self.assertTrue(browser.browser("return (await fetch(arguments[0])).ok;", browser.browser(icon)))
        self.assertEqual(self.sent(), {"key": "key-Pixel", "urls": ["http://example.com/story?id=7"]})

    def test_the_page_when_there_is_nothing_else(self):
        self.link("Pixel")
        self.items("p", "Send Page to Pixel")
        self.assertEqual(self.sent(), {"key": "key-Pixel", "urls": [self.url]})
        desktop.shot("sent")

    def test_selected_text(self):
        self.link("Pixel")
        browser.page("window.getSelection().selectAllChildren(document.querySelector('p'));")
        self.items("p", "Send Selected Text to Pixel")
        self.assertEqual(self.sent(), {"key": "key-Pixel", "text": "Words to send"})

    def test_an_image_goes_as_a_file(self):
        self.link("Pixel")
        self.items("img", "Send Image to Pixel")
        (address,) = self.sent()["urls"]
        self.assertTrue(address.startswith("file://") and address.endswith(".png"), address)
        sent = browser.browser(
            "const bytes = new Uint8Array(await (await fetch(arguments[0])).arrayBuffer()); return bytes.length;", address
        )
        self.assertEqual(sent, (desktop.pages / "red planet.png").stat().st_size)

    def test_an_image_without_a_name_gets_one(self):
        self.link("Pixel")
        browser.page(
            "document.querySelector('img').src = arguments[0];",
            "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAAAAAAALAAAAAABAAEAAAICRAEAOw==",
        )
        browser.page("document.querySelector('img').width = 100;")
        self.items("img", "Send Image to Pixel")
        (address,) = self.sent()["urls"]
        self.assertTrue(address.endswith(".gif"), address)

    def test_a_refusal_is_said_in_a_notification(self):
        self.link("Pixel")
        desktop.core.refusal = "Pixel isn't connected"
        browser.browser(CATCH_NOTICES)
        self.items("p", "Send Page to Pixel")
        self.assertEqual(eventually(notices, "it said so"), [["Couldn't send to Pixel", "Pixel isn't connected", []]])

    def test_devices_are_back_after_mars_core_restarts(self):
        self.link("Pixel")
        desktop.core.stop()
        time.sleep(0.3)
        self.assertEqual(self.items("p"), [])
        desktop.start_core()
        desktop.core.link("Pixel")
        eventually(lambda: desktop.core.clients, "the browser found core again")
        self.assertEqual(self.items("p"), ["Send Page to Pixel"])

    def test_quick_changes_of_its_switch_leave_the_devices_right(self):
        choices = [desktop.home / name for name in ("off.json", "on.json")]
        choices[0].write_text(json.dumps({"send_to_device": False}))
        choices[1].write_text("{}")
        off, on = map(str, choices)
        for file in (off, on, off, on):
            browser.browser(APPLY_CHOICES, file)
        time.sleep(0.5)
        self.link("Fold")
        self.assertEqual(self.items("p"), ["Send Page to Fold"])

    def test_several_devices_are_a_list(self):
        self.link("Pixel", "Tab")
        self.assertEqual(self.items("p", "Tab"), ["Send Page to Device", "Pixel", "Tab"])
        self.assertEqual(self.sent()["key"], "key-Tab")


    def film(self, host, path, around="{}"):
        """A page of a video site, its film playing from the 65th second."""
        self.link("Pixel")
        video = "<video muted width=640 height=360 src=/film.webm></video><p>About it</p>"
        browser.open(desktop.page(path, around.format(video), host))
        browser.page("""
            const video = document.querySelector("video");
            await video.play();
            // our server gives a file from its start only: until it is all here, a later second is
            // one the browser can't go to
            while (video.seekable.end(0) < 80) await new Promise(more => setTimeout(more, 50));
            video.currentTime = 65.4;
            await new Promise(there => video.addEventListener("seeked", there, { once: true }));
        """)

    def test_a_video_continues_where_it_is_and_stops_here(self):
        for host, path, starts in (
            ("www.youtube.com", "watch", r"/watch\?t=6[5-9]s$"),
            ("vimeo.com", "76979871", r"/76979871#t=6[5-9]s$"),
            ("www.twitch.tv", "videos/123", r"/videos/123\?t=0h1m[5-9]s$"),
        ):
            with self.subTest(host):
                desktop.core.sent.clear()
                self.film(host, path)
                self.items("p", "Continue Video on Pixel")
                self.assertRegex(self.sent()["urls"][0], starts)
                eventually(lambda: browser.page("return document.querySelector('video').paused;"), "it stopped here")

    def test_a_video_page_can_go_without_stopping_it(self):
        self.film("www.youtube.com", "watch")
        self.assertEqual(self.items("p", "Send Page to Pixel"), ["Continue Video on Pixel", "Send Page to Pixel"])
        self.assertRegex(self.sent()["urls"][0], "/watch$")
        self.assertFalse(browser.page("return document.querySelector('video').paused;"))

    def test_a_page_that_hangs_still_goes(self):
        self.film("www.youtube.com", "watch")
        busy = "const until = Date.now() + 6000; setTimeout(() => { while (Date.now() < until); }, 1500);"
        browser.page(f"Cu.waiveXrays(window).eval({json.dumps(busy)});")
        self.items("p")
        time.sleep(2)
        started = time.monotonic()
        browser.browser("""
            const popup = document.getElementById("contentAreaContextMenu");
            [...popup.querySelectorAll("menuitem.mars-send-to-device")][0].doCommand();
        """)
        self.assertRegex(self.sent()["urls"][0], "/watch$")
        self.assertLess(time.monotonic() - started, 3)

    def test_the_second_of_an_ad_isnt_the_videos(self):
        self.film("www.youtube.com", "watch", "<div class=ad-showing>{}</div>")
        self.items("p", "Continue Video on Pixel")
        self.assertRegex(self.sent()["urls"][0], "/watch$")

    def test_a_video_that_couldnt_be_sent_plays_on(self):
        self.film("www.youtube.com", "watch")
        desktop.core.refusal = "Pixel isn't connected"
        browser.browser(CATCH_NOTICES)
        self.items("p", "Continue Video on Pixel")
        eventually(notices, "it said so")
        self.assertFalse(browser.page("return document.querySelector('video').paused;"))


class CopyImageText(unittest.TestCase):
    """The words in an image, with a stand-in for the part of mars-core that reads them."""

    def setUp(self):
        desktop.core.read.clear()
        desktop.core.words = "Hello from\na picture"
        desktop.core.refusal = None
        browser.browser("Services.clipboard.emptyClipboard(Services.clipboard.kGlobalClipboard);")

    def item(self, selector, choose=False):
        """Whether the menu on selector has the item, which is then clicked."""
        browser.press("mouse", 2, middle_of(selector))
        return browser.browser(
            """
            const popup = document.getElementById("contentAreaContextMenu");
            for (let tries = 0; popup.state !== "open" && tries < 100; tries++) {
                await new Promise(resolve => setTimeout(resolve, 50));
            }
            const item = document.getElementById("context-imagetext");
            const shown = !item.hidden;
            if (arguments[0]) item.doCommand();
            popup.hidePopup();
            return shown && item.getAttribute("label");
            """,
            choose,
        )

    @staticmethod
    def copied():
        return browser.browser("return await navigator.clipboard.readText().catch(() => '');")

    @staticmethod
    def toast():
        return browser.browser("return document.getElementById('zen-toast-container').textContent"
                               " + [...document.querySelectorAll('#zen-toast-container label')].map(label => label.value ?? '').join(' ');")

    def assert_green(self, pixels):
        red, green, blue = pixels[:3]
        # ffmpeg rounds the colour its own way
        self.assertTrue(red == blue == 0 and 126 < green < 130, pixels[:3])

    def picture(self):
        (file,) = eventually(lambda: desktop.core.read, "core was asked to read it")
        _, size, _, pixels = file.split(b"\n", 3)
        width, height = map(int, size.split())
        self.assertEqual(len(pixels), width * height * 3)
        return width, height, pixels

    def test_the_words_are_copied(self):
        browser.open(desktop.page("picture.html", "<img src=green.png width=320><p>words</p>"))
        self.assertEqual(self.item("img", choose=True), "Copy Text From Image")
        width, height, pixels = self.picture()
        self.assertEqual((width, height), (640, 360), "it is read as sharp as it is, not as it is shown")
        self.assert_green(pixels)
        eventually(lambda: self.copied() == "Hello from\na picture", "they are on the clipboard")
        eventually(lambda: "Text copied" in self.toast() and "Hello from a picture" in self.toast(), "it said so")
        desktop.shot("text-copied")
        self.assertEqual(list((desktop.runtime / "mars-browser").glob("*.ppm")), [])

    def test_only_an_image_has_it(self):
        browser.open(desktop.page("picture.html", "<img src=green.png width=320><p>words</p>"))
        self.assertFalse(self.item("p"))

    def test_one_of_another_site_in_a_frame_is_read_too(self):
        inner = desktop.page("inner.html", "<body style='margin:0'><img src=green.png width=320>", "vimeo.com")
        browser.open(desktop.page("outer.html", f"<iframe src='{inner}' width=400 height=300></iframe>"))
        time.sleep(1)
        with browser.frame(0):
            self.item("img", choose=True)
        self.assertEqual(self.picture()[:2], (640, 360))

    def test_one_the_page_itself_may_not_read_is_read(self):
        there = desktop.page("x.html", "", "vimeo.com").replace("x.html", "green.png")
        browser.open(desktop.page("picture.html", f"<img src='{there}' width=320>"))
        self.item("img", choose=True)
        self.assert_green(self.picture()[2])

    def test_a_drawing_is_read_on_the_ground_it_stands_on(self):
        drawing = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 50'><circle cx='50' cy='25' r='5' fill='white'/></svg>"
        browser.open(desktop.page("drawing.html", f'<body style="background:#102030"><img width=300 src="data:image/svg+xml,{drawing.replace("#", "%23")}">'))
        self.item("img", choose=True)
        width, height, pixels = self.picture()
        self.assertEqual((width, height), (600, 300))
        self.assertEqual(pixels[:3], bytes([0x10, 0x20, 0x30]))

    def test_no_words_and_no_answer_are_said(self):
        browser.open(desktop.page("picture.html", "<img src=green.png width=320>"))
        desktop.core.words = ""
        self.item("img", choose=True)
        eventually(lambda: "No text found" in self.toast(), "it said so")
        self.assertEqual(self.copied(), "")
        desktop.core.refusal = "OCR failed"
        browser.browser(CATCH_NOTICES)
        self.item("img", choose=True)
        self.assertEqual(eventually(notices, "it said so"), [["Couldn't read the image", "OCR failed", []]])


class SignInCodes(unittest.TestCase):
    ONE = "<body style='padding:200px'><label for=c>Code</label> <input id=c autocomplete=one-time-code><input id=other name=address>"
    SIX = "<body style='padding:200px'><div>" + "<input class=box maxlength=1 size=1>" * 6 + "</div>"
    OFFER = "const offer = gBrowser.selectedBrowser.closest('.browserStack').querySelector('.mars-sign-in-code:not([leaving])');"

    def setUp(self):
        desktop.core.tell_code(None)

    def ask(self, body, selector="input", **at):
        browser.open(desktop.page("sign-in.html", body, **at))
        self.focus(selector)

    @staticmethod
    def focus(selector):
        browser.page("document.querySelector(arguments[0]).focus();", selector)

    def offer(self):
        return browser.browser(self.OFFER + "return offer && [...offer.children].map(line => line.textContent);")

    def offered(self):
        return eventually(self.offer, "the code is offered")

    def assert_none(self):
        time.sleep(0.5)
        self.assertIsNone(self.offer())

    def click(self):
        time.sleep(0.5)
        browser.browser(self.OFFER + "offer.click();")

    @staticmethod
    def values():
        return browser.page("return [...document.querySelectorAll('input')].map(field => field.value);")

    def test_one_that_comes_while_the_field_waits_is_filled_by_a_click(self):
        self.ask(self.ONE)
        self.assert_none()
        browser.page("Cu.waiveXrays(window).eval(`heard = []; const field = document.querySelector('#c'); field.addEventListener('input', () => heard.push(field.value))`);")
        desktop.core.tell_code("123456")
        self.assertEqual(self.offered(), ["123 456", "Fill in on 127.0.0.1", "From Example · Mail"])
        desktop.shot("sign-in-code")
        self.assertEqual(self.values()[0], "", "nothing before the click")
        self.click()
        eventually(lambda: self.values()[0] == "123456", "it was filled in")
        self.assertEqual(browser.page("return Cu.waiveXrays(window).heard.join();"), "123456")
        self.assertEqual(browser.page("return document.activeElement.id;"), "c")
        browser.page("document.querySelector('#c').value = '';")
        self.focus("#other")
        self.focus("#c")
        self.assert_none()

    def test_it_stands_under_the_field(self):
        for zoom in (1, 1.5):
            with self.subTest(zoom):
                desktop.core.tell_code("123456")
                self.ask(self.ONE)
                browser.browser("ZoomManager.zoom = arguments[0];", zoom)
                self.focus("#other")
                time.sleep(0.5)
                self.focus("#c")
                self.offered()
                time.sleep(0.5)
                box = browser.page("const box = document.querySelector('#c').getBoundingClientRect(); return [box.left, box.bottom];")
                x, y = browser.browser(self.OFFER + "const page = gBrowser.selectedBrowser.getBoundingClientRect(), box = offer.getBoundingClientRect(); return [box.left - page.left, box.top - page.top];")
                self.assertAlmostEqual(x, box[0] * zoom, delta=2)
                self.assertAlmostEqual(y, box[1] * zoom + 6, delta=2)
                browser.browser("ZoomManager.zoom = 1;")

    def test_it_stands_over_a_field_at_the_bottom_and_moves_with_it(self):
        desktop.core.tell_code("123456")
        self.ask("<body style='height:4000px;margin:0'><input autocomplete=one-time-code style='position:absolute;top:1200px'>")
        self.offered()
        place = self.OFFER + "return offer.getBoundingClientRect().top;"
        browser.page("scrollTo(0, 900); await new Promise(done => setTimeout(done, 400));")
        before = browser.browser(place)
        browser.page("scrollTo(0, 1000); await new Promise(done => setTimeout(done, 400));")
        self.assertAlmostEqual(before - browser.browser(place), 100, delta=2)
        browser.page("scrollTo(0, 1200 - innerHeight + 40); await new Promise(done => setTimeout(done, 400));")
        self.assertTrue(browser.browser(self.OFFER + "return offer.hasAttribute('over');"))

    def test_six_boxes_get_a_number_each(self):
        desktop.core.tell_code("123456")
        self.ask(self.SIX)
        self.offered()
        self.focus(".box:nth-child(2)")
        self.offered()
        self.click()
        eventually(lambda: self.values() == list("123456"), "each has its own")

    # Ways sites and the libraries they use build the boxes of a code: what is written on each box, and
    # what their script does with a letter. "late" takes it in a moment later, as frameworks do, and
    # knows only what it had when the box was drawn.
    ALIKE = "type=text style='width:48px;height:48px;font-size:20px;box-sizing:border-box'"
    TAKES = {
        "nothing": "",
        "late": """box.addEventListener("input", () => {
            if (box.value.length > 1) { box.value = ""; return; }
            const next = [...known]; next[at] = box.value;
            setTimeout(() => { known = next; boxes[at + 1]?.focus(); }, 5); });""",
        "slowly": """box.addEventListener("input", () => setTimeout(() => boxes[at + 1]?.focus(), 90));""",
    }

    def boxes(self, says, attributes, takes, depth=1, count=4):
        box = "<div>" * depth + f"<input {self.ALIKE} {attributes}>" + "</div>" * depth
        return (f"<body style='padding:200px'><h2>Welcome</h2><section><p>{says}</p><div style='display:flex;gap:12px'>{box * count}</div></section>"
                "<script>let known = []; const boxes = [...document.querySelectorAll('input')];"
                f"boxes.forEach((box, at) => {{ {self.TAKES[takes]} }});</script>")

    def test_boxes_however_they_are_built(self):
        for name, says, attributes, takes, depth in (
            ("bare, words above, deep", "Enter OTP sent to your phone", "", "late", 6),
            ("bare, words above, flat", "Enter OTP sent to your phone", "", "late", 0),
            ("the whole length on each", "We sent a verification message", "maxlength=4 inputmode=numeric", "late", 2),
            ("named for a screen reader", "", "aria-label='Please enter OTP character'", "late", 1),
            ("one letter each, no words", "", "maxlength=1", "nothing", 1),
            ("slow to go on", "Your code", "maxlength=1", "slowly", 1),
            ("hidden letters", "Enter the PIN", "maxlength=1 type=password", "nothing", 1),
        ):
            with self.subTest(name):
                desktop.core.tell_code("4821")
                self.ask(self.boxes(says, attributes, takes, depth))
                self.assertEqual(self.offered()[0], "4821")
                self.click()
                eventually(lambda: self.values() == list("4821"), f"each has its own: {self.values()}")

    def test_an_unseen_field_under_drawn_boxes(self):
        desktop.core.tell_code("123456")
        self.ask("<body style='padding:200px'><p>Enter the 6-digit code</p><div style='position:relative;width:300px;height:50px;border:1px solid'>"
                 "<input maxlength=6 inputmode=numeric style='position:absolute;inset:0;width:100%;height:100%;opacity:0'></div>")
        self.offered()
        self.click()
        eventually(lambda: self.values() == ["123456"], "it has the whole code")

    def test_boxes_for_something_else(self):
        desktop.core.tell_code("4821")
        for name, page in (
            ("scores", self.boxes("Points in each round", "", "nothing")),
            ("an address", self.boxes("Address of the router", "maxlength=3", "nothing")),
            ("a longer code", self.boxes("Enter OTP", "maxlength=1", "nothing", count=6)),
            ("a number the code goes to", "<body style='padding:200px'><p>Mobile number</p><input type=tel maxlength=10><p>We send an OTP to it</p>"),
            ("a search on a page about codes", "<body style='padding:200px'><p>Your verification code, explained</p><input name=q>"),
            ("another field between", "<body style='padding:200px'><p>Enter OTP</p><input name=first><p>Floor</p><input type=number>"),
        ):
            with self.subTest(name):
                self.ask(page, "input:last-of-type" if "between" in name else "input")
                self.assert_none()

    def test_the_code_stops_where_the_keyboard_leaves_its_field(self):
        desktop.core.tell_code("4821")
        self.ask(self.boxes("Enter OTP", "maxlength=1", "nothing") + "<script>boxes[1].addEventListener('focus', () => note.focus());</script><textarea id=note></textarea>")
        browser.page("document.body.insertAdjacentHTML('beforeend', '<textarea id=note></textarea>');")
        self.offered()
        self.click()
        time.sleep(1)
        self.assertEqual(browser.page("return document.querySelector('#note').value;"), "")

    def test_which_fields_ask_for_a_code(self):
        desktop.core.tell_code("123456")
        for field, asks in (
            ("name=loginOtp", True),
            ("placeholder='Enter the verification code'", True),
            ("name=code maxlength=6", True),
            ("name=code", False),
            ("name=otc", True),
            ("name=otp style=width:1px;height:1px;border:0;padding:0", False),
            ("name=zip_code maxlength=5", False),
            ("name=promo_code maxlength=8", False),
            ("name=security_code maxlength=4 autocomplete=cc-csc", False),
            ("name=email", False),
            ("name=otp readonly", False),
        ):
            with self.subTest(field):
                self.ask(f"<body style='padding:200px'><input {field}>")
                if asks:
                    self.offered()
                else:
                    self.assert_none()

    def test_one_for_a_site_is_offered_there_alone(self):
        desktop.core.tell_code("123456", domain="vimeo.com")
        self.ask(self.ONE)
        self.assert_none()
        self.ask(self.ONE, host="vimeo.com")
        self.offered()

    def test_a_frame_of_another_site_needs_a_code_that_names_it(self):
        desktop.core.tell_code("123456", domain="vimeo.com")
        inner = desktop.page("inner.html", self.ONE, "vimeo.com")
        browser.open(desktop.page("outer.html", f"<body style='margin:0'><iframe src='{inner}' width=700 height=500 style='border:0;margin:50px'></iframe>"))
        time.sleep(1)
        with browser.frame(0):
            self.focus("#c")
        self.assertEqual(self.offered()[1], "Fill in on vimeo.com")
        x = browser.browser(self.OFFER + "return offer.getBoundingClientRect().left - gBrowser.selectedBrowser.getBoundingClientRect().left;")
        self.assertGreater(x, 240, "past the frame's own margin and the page's")
        for domain in (None, "com"):
            desktop.core.tell_code("654321", domain=domain)
            time.sleep(0.5)
            self.assertIsNone(self.offer(), domain)

    def test_the_site_is_named_by_the_end_nobody_else_can_have(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE, host="accounts.bank.example.vimeo.com")
        self.assertEqual(self.offered()[1], "Fill in on vimeo.com")

    def test_clicks_one_after_another_never_fill(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE)
        self.offered()
        browser.browser(self.OFFER + "for (let at = 0; at < 12; at++) { offer.click(); await new Promise(next => setTimeout(next, 200)); }")
        self.assertEqual(self.values()[0], "")
        self.click()
        eventually(lambda: self.values()[0] == "123456", "one that is meant does")

    def test_words_of_a_stranger_stay_short(self):
        desktop.core.tell_code("123456", **{"from": "Your bank " * 40})
        self.ask(self.ONE)
        self.assertLessEqual(len(self.offered()[2]), 65)

    def test_it_goes_with_the_field_the_code_and_what_is_typed(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE)
        self.offered()
        self.focus("#other")
        self.assert_none()
        self.focus("#c")
        self.offered()
        desktop.core.tell_code(None)
        eventually(lambda: self.offer() is None, "it no longer works")
        desktop.core.tell_code("654321")
        self.offered()
        browser.type("6")
        eventually(lambda: self.offer() is None, "they type it themselves")

    def test_a_click_already_on_its_way_isnt_one_on_it(self):
        self.ask(self.ONE)
        desktop.core.tell_code("123456")
        self.offered()
        browser.browser(self.OFFER + "offer.click();")
        time.sleep(0.3)
        self.assertEqual(self.values()[0], "")

    def test_a_click_on_one_the_page_moved_under_it_isnt_one(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE)
        self.offered()
        time.sleep(0.6)
        browser.page("document.body.style.paddingTop = '300px'; window.dispatchEvent(new Event('resize'));")
        time.sleep(0.1)
        browser.browser(self.OFFER + "offer.click();")
        time.sleep(0.3)
        self.assertEqual(self.values()[0], "")

    def test_it_goes_when_the_site_takes_the_field_away_or_the_page_is_left(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE)
        self.offered()
        browser.page("document.querySelector('#c').remove();")
        eventually(lambda: self.offer() is None, "the field is gone")
        self.ask(self.ONE)
        self.offered()
        browser.page("location.href = arguments[0];", desktop.page("next.html", "<p>next</p>"))
        eventually(lambda: self.offer() is None, "the page is gone")

    def test_not_on_a_page_anyone_can_listen_to(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE, host="www.twitch.tv")
        self.assert_none()

    def test_its_switch_works_while_a_field_asks(self):
        desktop.core.tell_code("123456")
        self.ask(self.ONE)
        self.offered()
        choices = desktop.home / "codes.json"
        choices.write_text(json.dumps({"sign_in_codes": False}))
        browser.browser(APPLY_CHOICES, str(choices))
        eventually(lambda: self.offer() is None, "it went with its switch")
        choices.write_text("{}")
        browser.browser(APPLY_CHOICES, str(choices))
        self.ask(self.ONE)
        self.offered()

    def test_others_who_see_the_screen_dont_see_it(self):
        desktop.core.tell_code("123456", hidden=True)
        self.ask(self.ONE)
        self.assertEqual(self.offered(), ["Fill in code", "Fill in on 127.0.0.1", "From Mail"])

    def test_none_in_a_tab_behind(self):
        self.ask(self.ONE)
        browser.open(desktop.page("front.html", "<p>in front</p>"))
        desktop.core.tell_code("123456")
        time.sleep(0.5)
        self.assertEqual(browser.browser("return document.querySelectorAll('.mars-sign-in-code').length;"), 0)


APP = """
    const app = [...Services.wm.getEnumerator("navigator:browser")].find(
        window => window.document.documentElement.hasAttribute("taskbartab") && !window.closed);
"""
INSTALL_AS_APP = """
    const popup = document.getElementById("tabContextMenu");
    popup.openPopup(gBrowser.selectedTab, "after_start", 0, 0, true);
    await new Promise(shown => popup.addEventListener("popupshown", shown, { once: true }));
    const item = popup.querySelector(".mars-install-as-app");
    const label = !item.hidden && item.getAttribute("label");
    // the tab goes, and with it what this script is asked through
    if (label && arguments[0]) window.setTimeout(() => item.doCommand(), 100);
    popup.hidePopup();
    return label;
"""


def to_a_window(browser, of_an_app):
    """Scripts run there from here on."""
    for tab in browser.tabs():
        browser.call("WebDriver:SwitchToWindow", {"handle": tab})
        if browser.browser("return document.documentElement.hasAttribute('taskbartab');") == of_an_app:
            return
    raise AssertionError("no such window is open")


class WebApps(unittest.TestCase):
    def setUp(self):
        self.addCleanup(self.remove_all)
        browser.open(desktop.page("stays.html", "<p>stays in the browser</p>"))
        desktop.page("inside.html", "<h1>inside</h1>", "vimeo.com")
        self.site = desktop.page("mail.html", "<link rel=icon href='green.png'><h1>Mail</h1>", "vimeo.com")

    @staticmethod
    def remove_all():
        to_a_window(browser, of_an_app=False)
        browser.browser("""
            const { TaskbarTabs } = ChromeUtils.importESModule("moz-src:///browser/components/taskbartabs/TaskbarTabs.sys.mjs");
            const list = PathUtils.join(PathUtils.profileDir, "taskbartabs", "taskbartabs.json");
            for (const window of Services.wm.getEnumerator("navigator:browser")) {
                if (window.document.documentElement.hasAttribute("taskbartab")) window.close();
            }
            await new Promise(saved => window.setTimeout(saved, 1500));
            for (const { id } of (await IOUtils.exists(list)) ? (await IOUtils.readJSON(list)).taskbarTabs : []) {
                await TaskbarTabs.removeTaskbarTab(id);
            }
        """)
        eventually(lambda: not desktop.launchers(), "the apps went")

    @staticmethod
    def apps():
        return [window for window in desktop.windows() if ".webapp-" in window["class"]]

    def make_app(self):
        browser.open(self.site)
        self.assertEqual(browser.browser(INSTALL_AS_APP, True), "Install as App")
        (window,) = eventually(self.apps, "the app opened")
        to_a_window(browser, of_an_app=False)
        browser.until(APP + "return Boolean(app?.document.querySelector('.mars-web-app-strip'));", what="it has its strip")
        eventually(desktop.launchers, "it has a launcher")
        return window

    def test_a_site_becomes_an_app_with_a_name_and_an_icon(self):
        window = self.make_app()
        (launcher,) = desktop.launchers()
        self.assertEqual(window["class"], launcher.stem, "the dock finds the launcher by the window")
        entry = dict(line.split("=", 1) for line in launcher.read_text().splitlines() if "=" in line)
        self.assertEqual(entry["Name"], "Vimeo")
        eventually(lambda: Path(entry["Icon"]).exists(), "its icon is there")
        eventually(lambda: self.apps()[0]["title"] == "mail.html — Vimeo", "the browser's name isn't in its title")
        self.assertEqual(browser.browser("return [...gBrowser.tabs].some(tab => tab.linkedBrowser.currentURI.spec === arguments[0]);", self.site), False)
        shown = browser.browser(APP + """
            const seen = id => app.document.getElementById(id).getBoundingClientRect().width > 0;
            return ["navigator-toolbox", "tabbrowser-tabpanels"].map(seen);
        """)
        self.assertEqual(shown, [False, True], "no sidebar beside the page")
        desktop.shot("web-app")

    def test_another_site_is_named_and_the_way_back_works(self):
        self.make_app()
        go = APP + "app.gBrowser.selectedBrowser.loadURI(Services.io.newURI(arguments[0]), { triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal() });"
        says = APP + """
            const strip = app.document.querySelector(".mars-web-app-strip");
            return [strip.querySelector(".site").textContent, strip.checkVisibility({ opacityProperty: true }) && strip.getBoundingClientRect().bottom <= app.document.getElementById("tabbrowser-tabpanels").getBoundingClientRect().top + 1];
        """
        browser.browser(go, desktop.page("inside.html", "<h1>inside</h1>", "vimeo.com"))
        time.sleep(1)
        self.assertEqual(browser.browser(says), ["Vimeo", False])
        browser.browser(go, desktop.page("away.html", "<h1>away</h1>", "www.youtube.com"))
        eventually(lambda: browser.browser(says) == ["youtube.com", True], "it says where it is")
        desktop.shot("web-app-away")
        browser.browser(APP + "app.document.querySelector('.mars-web-app-strip .back').click();")
        eventually(lambda: browser.browser(says) == ["Vimeo", False], "it is home again")

    def test_a_site_that_is_an_app_goes_to_its_window(self):
        window = self.make_app()
        browser.open(self.site)
        browser.browser(INSTALL_AS_APP, True)
        time.sleep(3)
        self.assertEqual([app["address"] for app in self.apps()], [window["address"]])
        self.assertEqual(len(desktop.launchers()), 1)

    def test_one_removed_elsewhere_can_be_made_again(self):
        self.make_app()
        browser.browser(APP + "app.close();")
        eventually(lambda: not self.apps(), "it closed")
        desktop.launchers()[0].unlink()
        to_a_window(browser, of_an_app=False)
        self.make_app()

    def test_it_goes_back_to_the_browser(self):
        self.make_app()
        browser.browser(APP + "app.document.querySelector('#mars-web-app-menu menuitem').doCommand();")
        eventually(lambda: not self.apps(), "its window closed")
        browser.until("return [...gBrowser.tabs].some(tab => tab.linkedBrowser.currentURI.spec === arguments[0]);", self.site, what="its page is a tab")
        self.assertEqual(len(desktop.launchers()), 1, "it is still an app")

    def test_its_menu_removes_it(self):
        self.make_app()
        to_a_window(browser, of_an_app=True)
        # from here on only the question is asked about: anything else would dismiss it
        browser.browser("window.setTimeout(() => document.querySelector('#mars-web-app-menu menuitem:last-child').doCommand(), 200);")
        self.assertIn("Vimeo", eventually(browser.question, "it asks"))
        desktop.shot("web-app-remove")
        browser.call("WebDriver:AcceptAlert")
        to_a_window(browser, of_an_app=False)
        eventually(lambda: not self.apps() and not desktop.launchers(), "it went, launcher and all")

    def test_what_cant_be_an_app_isnt_offered(self):
        browser.browser("gBrowser.selectedTab = gBrowser.addTrustedTab('about:support');")
        time.sleep(1)
        self.assertFalse(browser.browser(INSTALL_AS_APP, False))


class InstallOffer(unittest.TestCase):
    CARD = "const card = gBrowser.selectedBrowser.closest('.browserStack').querySelector('.mars-install-card:not([leaving])');"
    # longer than a page is watched before it is asked about
    CONSIDERED = 10

    def setUp(self):
        self.addCleanup(WebApps.remove_all)
        (desktop.pages / "app.webmanifest").write_text(json.dumps({
            "name": "Red Planet Mail", "start_url": "/", "display": "standalone",
            "icons": [{"src": "/green.png", "sizes": "640x360", "type": "image/png"}],
        }))  # fmt: skip
        self.forget()
        self.known_for(5)

    @staticmethod
    def forget():
        browser.browser("""
            const { PlacesUtils } = ChromeUtils.importESModule("resource://gre/modules/PlacesUtils.sys.mjs");
            await PlacesUtils.history.clear();
            Cc["@mozilla.org/content-pref/service;1"].getService(Ci.nsIContentPrefService2).removeAllDomains(null);
        """)

    @staticmethod
    def known_for(visits):
        browser.browser("""
            const { PlacesUtils } = ChromeUtils.importESModule("resource://gre/modules/PlacesUtils.sys.mjs");
            const visits = Array.from({ length: arguments[1] }, (_, at) => ({ date: new Date(Date.now() - (at + 1) * 3600e3) }));
            await PlacesUtils.history.insert({ url: arguments[0], visits });
        """, desktop.page("known.html", "", "vimeo.com"), visits)

    def visit(self, head="<link rel=manifest href=/app.webmanifest>"):
        browser.open(desktop.page("pwa.html", head + "<link rel=icon href=green.png><h1>Mail</h1>", "vimeo.com"))

    def card(self):
        return browser.browser(self.CARD + "return card && [card.querySelector('.title').textContent, card.querySelector('.site').textContent];")

    def assert_none(self):
        time.sleep(self.CONSIDERED)
        self.assertIsNone(self.card())

    def test_a_site_that_works_as_an_app_is_offered_and_installed(self):
        self.visit()
        self.assertEqual(eventually(self.card, "it is offered"), ["Red Planet Mail", "vimeo.com"])
        desktop.shot("install-offer")
        browser.browser(self.CARD + "window.setTimeout(() => card.querySelector('.install').click(), 100);")
        eventually(WebApps.apps, "the app opened")
        eventually(desktop.launchers, "it has a launcher")
        self.assertIn("Name=Red Planet Mail", desktop.launchers()[0].read_text())
        to_a_window(browser, of_an_app=False)
        browser.browser("Cc['@mozilla.org/content-pref/service;1'].getService(Ci.nsIContentPrefService2).removeAllDomains(null);")
        self.visit()
        self.assert_none()

    def test_closed_it_doesnt_come_again(self):
        self.visit()
        eventually(self.card, "it is offered")
        browser.browser(self.CARD + "card.querySelector('.close').click();")
        eventually(lambda: self.card() is None, "it went")
        browser.open(desktop.page("elsewhere.html", "<p>elsewhere</p>"))
        self.visit()
        self.assert_none()

    def test_not_for_a_site_nobody_comes_back_to_or_that_is_a_page(self):
        self.forget()
        self.visit()
        self.assert_none()
        self.known_for(5)
        self.visit(head="")
        self.assert_none()

    def test_it_goes_with_its_page(self):
        self.visit()
        eventually(self.card, "it is offered")
        browser.open(desktop.page("elsewhere.html", "<p>elsewhere</p>"))
        time.sleep(1)
        self.assertEqual(browser.browser("return document.querySelectorAll('.mars-install-card').length;"), 0)


class WebAppsAlone(unittest.TestCase):
    """With a browser of its own, as it is closed and started again."""

    def test_it_starts_by_itself_and_once(self):
        own = Desktop(**{"zen.view.compact.enable-at-startup": False})
        self.addCleanup(own.close)
        own.start_bus()
        other = own.page("other.html", "<p>a page</p>")
        own.browser.open(own.page("index.html", "<h1>Mail</h1>", "vimeo.com").removesuffix("index.html"))
        own.browser.browser(INSTALL_AS_APP, True)
        (launcher,) = eventually(own.launchers, "it has a launcher")
        to_a_window(own.browser, of_an_app=False)
        own.browser.browser("window.setTimeout(() => Services.startup.quit(Ci.nsIAppStartup.eAttemptQuit), 200);")
        own.zen.wait(60)
        own.browser.link.close()
        own.browser = None
        classes = lambda: sorted(window["class"] for window in own.windows())

        own.zen = own.launch(launcher)
        eventually(lambda: classes() == [launcher.stem], "the app alone, and nothing of the browser", 60)
        sockets = own.runtime / "mars-browser/zen"
        eventually(lambda: sockets.exists() and list(sockets.iterdir()), "Mars's part runs in it")
        own.shot("web-app-alone")
        subprocess.run([ZEN, "--profile", str(own.home / "profile"), other], env=own.env, timeout=30)
        eventually(lambda: classes() == ["zen", launcher.stem], "a link opens in the browser")
        self.assertEqual(json.loads(own.rig("h", "-j", "activewindow"))["class"], "zen")
        own.launch(launcher).wait(30)
        eventually(lambda: json.loads(own.rig("h", "-j", "activewindow"))["class"] == launcher.stem, "it came to the front")
        self.assertEqual(classes(), ["zen", launcher.stem], "and there is still one")


class FloatingPopUps(unittest.TestCase):
    """A page opens its pop-ups here, and a small add-on does as a password manager's does."""

    ADD_ON = "pop-ups@test.mars"

    def setUp(self):
        self.addCleanup(self.close_all)
        self.sign_in = desktop.page("sign-in.html", "<h1>Sign in</h1>")
        browser.open(desktop.page("shop.html", "<h1>A shop</h1>"))
        self.before = {window["address"] for window in desktop.windows()}

    @staticmethod
    def close_all():
        browser.browser("""
            for (const other of Services.wm.getEnumerator("navigator:browser")) {
                if (other !== window) other.close();
            }
        """)
        eventually(lambda: len(desktop.windows()) == 1, "the others closed")

    def opened(self, title):
        """The new window, once it has its page's title and stands still."""
        def still():
            found = [window for window in desktop.windows() if window["address"] not in self.before]
            if not found or title not in found[0]["title"]:
                return None
            time.sleep(0.5)
            return found[0] if desktop.windows().count(found[0]) else None

        return eventually(still, f"a window with {title}")

    def open_from_page(self, features, address=None):
        browser.page("window.wrappedJSObject.open(arguments[0], '_blank', arguments[1]);", address or self.sign_in, features)

    def assert_in_the_middle(self, window, size):
        self.assertTrue(window["floating"])
        self.assertEqual(window["size"], size)
        middle = [at + length / 2 for at, length in zip(window["at"], window["size"], strict=True)]
        for where, screen in zip(middle, SCREEN, strict=True):
            self.assertAlmostEqual(where, screen / 2, delta=2)

    def toolbar_height(self):
        """What the browser adds over a page's own height."""
        return browser.browser("""
            const popUp = [...Services.wm.getEnumerator("navigator:browser")].find(other => other !== window);
            return popUp.outerHeight - popUp.gBrowser.selectedBrowser.getBoundingClientRect().height;
        """)

    def test_a_sites_floats_at_the_size_it_asks_for(self):
        self.open_from_page("width=480,height=640")
        window = self.opened("sign-in")
        self.assert_in_the_middle(window, [480, 640 + round(self.toolbar_height())])
        self.assertTrue(window["title"].startswith("sign-in.html"), window["title"])
        desktop.shot("pop-up-of-a-site")

    def test_one_with_no_page_yet_doesnt_show_its_size_as_its_title(self):
        self.open_from_page("width=480,height=640", "about:blank")
        window = self.opened("")
        self.assertRegex(window["initialTitle"], r"^Pop-up 480x\d+$")
        eventually(lambda: "480x" not in desktop.windows()[-1]["title"], "the browser's own title")

    def test_an_add_ons_floats_at_the_size_it_asks_for(self):
        folder = desktop.folder / "add-on"
        folder.mkdir(exist_ok=True)
        (folder / "manifest.json").write_text(json.dumps({
            "manifest_version": 2, "name": "Passwords", "version": "1", "background": {"scripts": ["open.js"]},
            "browser_specific_settings": {"gecko": {"id": self.ADD_ON}},
        }))  # fmt: skip
        (folder / "vault.html").write_text("<!doctype html><title>Vault</title><h1>Unlock</h1>")
        (folder / "open.js").write_text(
            "browser.windows.create({ url: 'vault.html', type: 'popup', width: 380, height: 630, left: 900, top: 80 });"
        )
        browser.call("Addon:Install", {"path": str(folder), "temporary": True})
        self.addCleanup(browser.call, "Addon:Uninstall", {"id": self.ADD_ON})
        self.assert_in_the_middle(self.opened("Vault"), [380, 630])
        desktop.shot("pop-up-of-an-add-on")

    def test_one_too_big_for_the_screen_stays_on_it(self):
        self.open_from_page("width=3000,height=2000")
        window = self.opened("sign-in")
        self.assertTrue(window["floating"])
        for at, length, screen in zip(window["at"], window["size"], SCREEN, strict=True):
            self.assertGreaterEqual(at, 0)
            self.assertLessEqual(at + length, screen)

    def test_one_the_browser_is_done_with_before_it_is_on_the_screen(self):
        """As on a busy computer, where GTK gets to send the window off only later."""
        browser.browser("""
            const watch = (shown, topic) => {
                Services.obs.removeObserver(watch, topic);
                const popUp = shown.QueryInterface(Ci.nsIInterfaceRequestor).getInterface(Ci.nsIDOMWindow);
                Services.obs.notifyObservers(popUp, "browser-delayed-startup-finished");
            };
            Services.obs.addObserver(watch, "xul-window-visible");
        """)
        self.open_from_page("width=480,height=640")
        window = self.opened("sign-in")
        self.assert_in_the_middle(window, [480, 640 + round(self.toolbar_height())])

    def test_two_of_one_size_at_once(self):
        for _ in range(2):
            self.open_from_page("width=480,height=640")

        def both():
            found = [window for window in desktop.windows() if "sign-in" in window["title"]]
            return found if len(found) == 2 else None

        self.assertEqual([window["floating"] for window in eventually(both, "both have their titles")], [True, True])

    def test_a_window_of_its_own_is_as_ever(self):
        browser.browser("OpenBrowserWindow();")
        window = self.opened("Zen Browser")
        self.assertEqual(window["initialTitle"], "Zen Browser")
        self.assertFalse(window["floating"])

    def test_switched_off_they_are_as_ever(self):
        choices = desktop.folder / "choices.json"
        self.addCleanup(lambda: (choices.write_text("{}"), browser.browser(APPLY_CHOICES, str(choices))))
        choices.write_text(json.dumps({"floating_pop_ups": False}))
        browser.browser(APPLY_CHOICES, str(choices))
        self.open_from_page("width=480,height=640")
        self.assertFalse(self.opened("sign-in")["floating"])


class WholePage(unittest.TestCase):
    # red at the top, green in the middle, blue at the end, under a bar that stays
    LONG = """<body style='margin:0'><div style='position:fixed;top:0;left:0;right:0;height:50px;background:#000'></div>
        <div style='height:2000px;background:#f00'></div><div style='height:2000px;background:#0f0'></div><div style='height:2000px;background:#00f'></div>"""

    def open(self, body, name="long.html"):
        browser.open(desktop.page(name, body))
        time.sleep(0.5)

    @staticmethod
    def ask():
        title = browser.browser("return encodeURIComponent(document.title);")
        return desktop.ask_hook(f"long-page {title}")["page"]

    def draw(self, number, is_cut=False):
        picture = desktop.folder / "whole page.png"
        picture.unlink(missing_ok=True)
        answer = desktop.ask_hook(f"whole-page {number} {picture.as_uri()}")
        self.assertEqual(answer, {"ok": True, "isCut": is_cut})
        pixels = subprocess.run(["ffmpeg", "-loglevel", "error", "-i", picture, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                                check=True, capture_output=True).stdout  # fmt: skip
        size = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0", picture],
                              check=True, capture_output=True, text=True).stdout  # fmt: skip
        width, height = map(int, size.strip().split(","))
        return height, lambda y: tuple(pixels[(y * width + width // 3) * 3 :][:3])

    def test_all_of_it_from_the_top_wherever_it_is_scrolled_to(self):
        self.open(self.LONG)
        browser.page(SCROLL, 3000)
        height, at = self.draw(self.ask())
        self.assertEqual(height, 6000)
        self.assertEqual([at(y) for y in (20, 60, 1990, 2010, 3990, 4010, 5990)],
                         [(0, 0, 0), (255, 0, 0), (255, 0, 0), (0, 255, 0), (0, 255, 0), (0, 0, 255), (0, 0, 255)],
                         "the bar is there once, at the top")  # fmt: skip
        self.assertEqual(browser.page("return window.scrollY;"), 3000, "and the page stayed where it was")

    def test_no_lines_where_the_pieces_meet_at_any_zoom(self):
        self.open("<body style='margin:0;background:#000'><div style='height:5000px;background:#000'></div>", "dark.html")
        self.addCleanup(browser.browser, "ZoomManager.zoom = 1;")
        for zoom in (0.8, 1.1, 1.33):
            with self.subTest(zoom):
                browser.browser("ZoomManager.zoom = arguments[0];", zoom)
                time.sleep(0.5)
                height, at = self.draw(self.ask())
                self.assertEqual([y for y in range(height - 2) if at(y) != (0, 0, 0)], [])

    def test_a_point_says_which_page_of_the_window(self):
        self.open(self.LONG)
        title = browser.browser("return encodeURIComponent(document.title);")
        for point in ("400,400", "-5,99999"):
            self.assertIsNotNone(desktop.ask_hook(f"long-page {title} {point}")["page"], point)

    def test_a_scrolling_part_inside_a_component(self):
        self.open("""<body style='margin:0;height:100vh;overflow:hidden'><main></main><script>
            document.querySelector("main").attachShadow({ mode: "closed" }).innerHTML =
                "<div style='height:100vh;overflow-y:auto'><div style='height:3000px;background:#f00'></div></div>";</script>""", "component.html")
        height, at = self.draw(self.ask())
        self.assertEqual((height, at(2990)), (3000, (255, 0, 0)))

    def test_a_chat_in_a_tab_behind_is_drawn_too(self):
        self.open("""<body style='margin:0;height:100vh;overflow:hidden'><div id=list style='height:100%;overflow-y:auto'>
            <div style='height:4000px;background:#f00'></div><div style='height:4000px;background:#00f'></div></div>""", "chat.html")
        number = self.ask()
        browser.open(desktop.page("front.html", "<p>in front</p>"))
        started = time.monotonic()
        height, at = self.draw(number)
        self.assertLess(time.monotonic() - started, 15)
        self.assertEqual((height, at(3990), at(4010)), (8000, (255, 0, 0), (0, 0, 255)))

    def test_a_page_that_changes_under_it_is_said_so(self):
        self.open("""<body style='margin:0;height:100vh;overflow:hidden'><div id=list style='height:100%;overflow-y:auto'>
            <div style='height:6000px;background:#f00'></div></div><script>
            list.addEventListener("scroll", () => { if (list.scrollTop > 1500) list.scrollTop += 900; });</script>""", "older.html")
        picture = desktop.folder / "none.png"
        self.assertEqual(desktop.ask_hook(f"whole-page {self.ask()} {picture.as_uri()}"),
                         {"ok": False, "why": "The page changed while it was drawn"})  # fmt: skip
        self.assertFalse(picture.exists())

    def test_none_when_the_screen_has_all_of_it(self):
        self.open("<p>short</p>", "short.html")
        self.assertIsNone(self.ask())
        browser.browser("gBrowser.selectedTab = gBrowser.addTrustedTab('about:support');")
        time.sleep(1)
        self.assertIsNone(self.ask())
        self.assertIsNone(desktop.ask_hook("long-page No%20such%20window")["page"])

    def test_a_page_that_keeps_still_while_a_part_scrolls(self):
        self.open("""<body style='margin:0;height:100vh;overflow:hidden;display:flex'><div style='width:200px;background:#000'></div>
            <div id=list style='flex:1;overflow-y:auto'><div style='height:1500px;background:#f00'></div><div style='height:1500px;background:#00f'></div></div>""", "mail.html")
        browser.page("document.querySelector('#list').scrollTop = 700;")
        height, at = self.draw(self.ask())
        self.assertEqual(height, 3000)
        self.assertEqual([at(y) for y in (5, 1490, 1510, 2990)], [(255, 0, 0), (255, 0, 0), (0, 0, 255), (0, 0, 255)])
        eventually(lambda: browser.page("return document.querySelector('#list').scrollTop;") == 700, "it was put back")

    def test_pictures_that_load_as_they_come_near(self):
        # an address of its own: a picture another tab still shows is there at once, however far down
        self.open("<body style='margin:0'><div style='height:20000px;background:#fff'></div><img loading=lazy src=green.png?far style='display:block;width:100%;height:500px'>", "late.html")
        self.assertFalse(browser.page("return document.images[0].complete && document.images[0].naturalWidth > 0;"))
        height, at = self.draw(self.ask())
        self.assertEqual(height, 20500)
        red, green, blue = at(20250)
        self.assertTrue(red < 5 and 120 < green < 135 and blue < 5, (red, green, blue))
        eventually(lambda: browser.page("return document.images[0].loading;") == "lazy", "the page is as it was")

    def test_one_too_long_for_a_picture_is_cut_at_its_end(self):
        self.open("<body style='margin:0'><div style='height:90000px;background:#f00'></div>", "endless.html")
        height, at = self.draw(self.ask(), is_cut=True)
        self.assertLessEqual(height, 32766)
        self.assertGreater(height, 15000)
        self.assertEqual(at(height - 5), (255, 0, 0))

    def test_it_is_the_page_of_then_and_gone_with_it(self):
        self.open(self.LONG)
        number = self.ask()
        browser.browser("globalThis.marsLong = gBrowser.selectedTab;")
        browser.open(desktop.page("front.html", "<p>in front</p>"))
        self.assertEqual(self.draw(number)[1](1000), (255, 0, 0), "not the tab in front")
        browser.browser("gBrowser.removeTab(marsLong);")
        time.sleep(0.5)
        self.assertEqual(desktop.ask_hook(f"whole-page {number} file:///tmp/none.png"), {"ok": False, "why": "The page was closed"})

    def test_both_menus_ask_mars_for_it(self):
        desktop.core.sent.clear()
        desktop.core.refusal = None
        self.open("<body style='margin:0'><p>words</p><div style='height:5000px'></div>")
        browser.press("mouse", 2, (600, 500))
        label = browser.browser("""
            const popup = document.getElementById("contentAreaContextMenu");
            for (let tries = 0; popup.state !== "open" && tries < 100; tries++) await new Promise(next => setTimeout(next, 50));
            const item = popup.querySelector(".mars-whole-page");
            const label = !item.hidden && item.getAttribute("label");
            item.doCommand();
            popup.hidePopup();
            return label;
        """)
        self.assertEqual(label, "Screenshot Full Page \u00b7 Mars")
        (asked,) = eventually(lambda: desktop.core.sent, "mars-core was asked")
        self.assertEqual(asked["browser"], browser.browser("return Services.appinfo.processID;"))
        self.assertEqual(self.draw(asked["page"])[0], browser.page("return document.documentElement.scrollHeight;"))

        desktop.core.sent.clear()
        browser.browser("""
            await PanelUI.show();
            await new Promise(next => setTimeout(next, 800));
        """)
        desktop.shot("whole-page-menu")
        self.assertEqual(browser.browser("const item = document.getElementById('mars-whole-page'); return [item.disabled, item.getAttribute('label')];"),
                         [False, "Screenshot Full Page \u00b7 Mars"])  # fmt: skip
        browser.browser("document.getElementById('mars-whole-page').doCommand();")
        eventually(lambda: desktop.core.sent, "mars-core was asked")

    def test_its_switch_works(self):
        choices = desktop.home / "whole.json"
        self.open(self.LONG)
        for choice, there in (({"whole_page": False}, False), ({}, True)):
            choices.write_text(json.dumps(choice))
            browser.browser(APPLY_CHOICES, str(choices))
            self.assertEqual(bool(self.ask()), there)
            self.assertEqual(browser.browser("return document.querySelectorAll('#contentAreaContextMenu .mars-whole-page').length;"), int(there))


class AutomaticPictureInPicture(unittest.TestCase):
    def setUp(self):
        # a film left playing opens a player of its own as soon as its tab is left
        self.addCleanup(browser.browser, "if (globalThis.marsFilm) gBrowser.removeTab(marsFilm);")
        self.addCleanup(close_players, desktop)

    def play(self, muted=False):
        browser.open(desktop.page("film.html", "<video width=640 height=360 src=film.webm></video>"))
        browser.page("const v = document.querySelector('video'); v.muted = arguments[0]; await v.play();", muted)
        browser.browser("globalThis.marsFilm = gBrowser.selectedTab;")

    def leave(self):
        """To another tab, with the keyboard in its text field."""
        browser.browser("""
            const triggeringPrincipal = Services.scriptSecurityManager.getSystemPrincipal();
            gBrowser.selectedTab = gBrowser.addTab(arguments[0], { triggeringPrincipal });
        """, desktop.page("other.html", "<input id=field autofocus>"))

    def test_it_follows_to_another_tab_and_goes_back(self):
        self.play()
        browser.call("Marionette:SetContext", {"value": "content"})
        film = browser.call("WebDriver:GetWindowHandle")["value"]
        self.leave()
        (player,) = eventually(desktop.players, "a player opened")
        time.sleep(0.5)
        others = [window["address"] for window in desktop.windows() if window["address"] != player["address"]]
        self.assertIn(desktop.active(), others, "the player took the keyboard")
        browser.browser("gBrowser.selectedTab = marsFilm;")
        eventually(lambda: not desktop.players(), "the video is back in its page")
        browser.call("WebDriver:SwitchToWindow", {"handle": film})
        at = "const v = document.querySelector('video'); return v.paused ? null : v.currentTime;"
        before = browser.page(at)
        self.assertIsNotNone(before, "it plays on there")
        eventually(lambda: browser.page(at) > before, "it goes on")

    def test_one_opened_by_hand_after_it_has_the_keyboard(self):
        self.play()
        self.leave()
        eventually(desktop.players, "a player opened")
        close_players(desktop)
        player = open_player(desktop, "wide")
        eventually(lambda: desktop.active() == player["address"], "the player has the keyboard")

    def go_to(self, workspace):
        desktop.rig("h", "dispatch", f"hl.dsp.focus({{ workspace = '{workspace}' }})")

    def test_it_follows_to_another_workspace_and_goes_back(self):
        self.addCleanup(self.go_to, 1)
        self.play()
        self.go_to(2)
        (player,) = eventually(desktop.players, "a player opened")
        self.assertEqual(player["at"], [SCREEN[0] - 576 - 40, 40])
        self.assertEqual(player["size"], [576, 324])
        self.assertNotEqual(desktop.active(), player["address"], "the player took the keyboard")
        self.go_to(1)
        eventually(lambda: not desktop.players(), "the video is back in its page")

    def test_it_comes_into_view_once(self):
        self.play()
        # over white, where a player that is still black shows too
        left, top, width, height = SCREEN[0] - 576 - 40, 40, 576, 324
        shown = desktop.film(6, (left + 10, top + 10, width - 20, height - 20), self.leave)
        came = next((at for at, light in enumerate(shown) if light < 240 and at and max(shown[:at]) > 250), None)
        self.assertIsNotNone(came, f"it came into view: {shown}")
        self.assertLess(max(shown[came:]), 245, f"it went again: {shown}")

    def test_it_can_be_closed_while_it_fades_in(self):
        self.addCleanup(self.go_to, 1)
        self.play()
        for _ in range(3):
            self.go_to(2)
            eventually(desktop.players, "a player opened")
            self.go_to(1)
            eventually(lambda: not desktop.players(), "the video is back in its page")
        time.sleep(1.5)
        self.assertEqual(desktop.rig("h", "configerrors"), "")

    def test_it_is_seen_in_the_end(self):
        self.addCleanup(self.go_to, 1)
        self.play()
        self.go_to(2)
        (player,) = eventually(desktop.players, "a player opened")
        for prop in ("opacity", "opacity_inactive"):
            seen = lambda: float(desktop.rig("h", "getprop", f"address:{player['address']}", prop)) == 1
            eventually(seen, f"{prop} is whole")

    def test_it_follows_to_an_app_that_covers_the_browser(self):
        app = desktop.rig("client", "cover")
        self.addCleanup(subprocess.run, ["kill", app])
        eventually(lambda: any(w["class"] == "cover" for w in desktop.windows()), "the app opened")
        self.play()
        desktop.rig("h", "dispatch", "hl.dsp.focus({ window = 'class:cover' })")
        fill = "hl.dsp.window.fullscreen({ mode = 'maximized' })"
        desktop.rig("h", "dispatch", fill)
        eventually(desktop.players, "a player opened")
        desktop.rig("h", "dispatch", fill)
        eventually(lambda: not desktop.players(), "the video is back in its page")

    def test_none_opens_over_something_in_full_screen(self):
        app = desktop.rig("client", "game")
        self.addCleanup(subprocess.run, ["kill", app])
        eventually(lambda: any(w["class"] == "game" for w in desktop.windows()), "the game opened")
        self.play()
        desktop.rig("h", "dispatch", "hl.dsp.focus({ window = 'class:game' })")
        desktop.rig("h", "dispatch", "hl.dsp.window.fullscreen({ mode = 'fullscreen' })")
        time.sleep(4)
        self.assertEqual(desktop.players(), [])

    def test_it_makes_way_for_a_game_and_plays_on(self):
        self.addCleanup(self.go_to, 1)
        self.addCleanup(desktop.core.play, False)
        self.play()
        browser.call("Marionette:SetContext", {"value": "content"})
        self.go_to(2)
        eventually(desktop.players, "a player opened")
        desktop.core.play(True)
        eventually(lambda: not desktop.players(), "it made way")
        time.sleep(3)
        self.assertEqual(desktop.players(), [], "it stays away")
        self.assertFalse(browser.page("return document.querySelector('video').paused;"), "it plays on")

    def test_one_opened_by_hand_stays_over_a_game(self):
        self.addCleanup(desktop.core.play, False)
        open_player(desktop, "wide")
        desktop.core.play(True)
        time.sleep(1)
        self.assertEqual(len(desktop.players()), 1)

    def test_its_button_hides_it_and_the_video_plays_on(self):
        self.play()
        self.leave()
        eventually(desktop.players, "a player opened")
        words = browser.browser(PLAYER + """
            const button = player.document.getElementById("minimize");
            const words = button.getAttribute("tooltip");
            button.click();
            return words;
        """)
        self.assertEqual(words, "Hide and keep playing")
        eventually(lambda: not desktop.players(), "it is hidden")
        time.sleep(1)
        self.assertEqual(desktop.players(), [])
        self.assertFalse(browser.page("return document.querySelector('video').paused;"), "it plays on")
        browser.browser("gBrowser.selectedTab = marsFilm;")
        time.sleep(0.5)
        self.leave()
        eventually(desktop.players, "it opens again the next time")

    def test_none_opens_behind_the_lock_screen(self):
        self.addCleanup(self.go_to, 1)
        self.addCleanup(desktop.core.lock, False)
        self.play()
        desktop.core.lock(True)
        self.go_to(2)
        time.sleep(4)
        self.assertEqual(desktop.players(), [])

    def test_the_next_player_of_any_program_has_the_keyboard(self):
        self.play()
        self.leave()
        eventually(desktop.players, "a player opened")
        self.assertEqual(desktop.rig("h", "eval", "assert(not mars_test_quiet())"), "ok")

    def test_a_silent_or_paused_video_stays(self):
        self.play(muted=True)
        self.leave()
        time.sleep(1)
        self.assertEqual(desktop.players(), [])

    def test_it_is_off_with_the_players_it_needs(self):
        choices = desktop.home / "choices.json"
        self.addCleanup(lambda: (choices.write_text("{}"), browser.browser(APPLY_CHOICES, str(choices))))
        choices.write_text(json.dumps({"picture_in_picture": False}))
        browser.browser(APPLY_CHOICES, str(choices))
        self.play()
        self.leave()
        time.sleep(1)
        self.assertEqual(desktop.players(), [])


class FinishedDownloads(unittest.TestCase):
    def setUp(self):
        browser.browser(CATCH_NOTICES)
        self.file = desktop.home / "Downloads/tall film.webm"
        self.file.parent.mkdir(exist_ok=True)
        self.file.unlink(missing_ok=True)

    def download(self, name="tall.webm", **options):
        browser.browser(
            """
            const { Downloads } = ChromeUtils.importESModule("resource://gre/modules/Downloads.sys.mjs");
            const [url, path, { isPrivate = false, ...options }] = arguments;
            const download = await Downloads.createDownload({
                source: { url, isPrivate }, target: path, ...options });
            globalThis.marsDid = [];
            download.launch = async () => marsDid.push("open");
            download.showContainingDirectory = async () => marsDid.push("show");
            await (await Downloads.getList(isPrivate ? Downloads.PRIVATE : Downloads.PUBLIC)).add(download);
            await download.start();
            """,
            f"http://127.0.0.1:{desktop.server.server_port}/{name}",
            str(self.file),
            options,
        )

    def test_it_can_be_opened_shown_and_sent(self):
        self.download()
        said = eventually(notices, "it said so")
        self.assertEqual(said, [["Download finished", "tall film.webm", ["Open", "Show in Files"]]])
        click_notice()
        browser.until("return marsDid.join() === 'open';", what="it opened")
        click_notice("Show in Files")
        browser.until("return marsDid.join() === 'open,show';", what="its folder opened")
        click_notice("Open")
        browser.until("return marsDid.join() === 'open,show,open';", what="it opened again")

    def test_one_nothing_opens_is_shown_in_its_folder(self):
        (desktop.pages / "strange.mars-unknown").write_bytes(b"\0\1\2")
        self.file = self.file.with_name("strange.mars-unknown")
        self.file.unlink(missing_ok=True)
        self.download("strange.mars-unknown")
        self.assertEqual(eventually(notices, "it said so")[0][2], ["Show in Files"])
        click_notice()
        browser.until("return marsDid.join() === 'show';", what="its folder opened")

    def test_a_file_gone_since_is_said(self):
        self.download()
        eventually(notices, "it said so")
        self.file.unlink()
        click_notice()
        eventually(lambda: len(notices()) == 2, "it said that the file is gone")
        self.assertEqual(notices()[1][:2], ["Couldn't find the file", "tall film.webm was moved or deleted"])

    def test_private_ones_and_those_the_browser_opens_are_not_told_of(self):
        self.download(isPrivate=True)
        self.download(launchWhenSucceeded=True)
        time.sleep(0.5)
        self.assertEqual(notices(), [])

    def test_its_switch_works(self):
        choices = desktop.home / "choices.json"
        self.addCleanup(lambda: (choices.write_text("{}"), browser.browser(APPLY_CHOICES, str(choices))))
        choices.write_text(json.dumps({"finished_downloads": False}))
        browser.browser(APPLY_CHOICES, str(choices))
        self.download()
        time.sleep(0.5)
        self.assertEqual(notices(), [], "it is off")
        choices.write_text("{}")
        browser.browser(APPLY_CHOICES, str(choices))
        time.sleep(0.5)
        self.download()
        eventually(notices, "it said so")


class ScrollToTop(unittest.TestCase):
    BUTTON = ".mars-scroll-to-top:not([leaving])"

    def setUp(self):
        browser.open(desktop.page("long.html", LONG))

    def scroll(self, *stops):
        for stop in stops:
            browser.page(SCROLL, stop)

    def test_only_far_down_and_on_the_way_up(self):
        self.scroll(1500, 1200)
        self.assertFalse(over_page(self.BUTTON), "too near the top")
        self.scroll(4000, 8000)
        self.assertFalse(over_page(self.BUTTON), "on the way down")
        self.scroll(7980)
        self.assertFalse(over_page(self.BUTTON), "hardly moved")
        self.scroll(7700)
        eventually(lambda: over_page(self.BUTTON), "the button came")
        self.scroll(8200)
        eventually(lambda: not over_page(self.BUTTON), "it left on the way down")

    def test_it_goes_to_the_top_and_leaves(self):
        self.scroll(8000, 7000)
        eventually(lambda: over_page(self.BUTTON), "the button came")
        time.sleep(0.4)
        desktop.shot("scroll-to-top")
        x, y = browser.browser(
            "const box = document.querySelector(arguments[0]).getBoundingClientRect();"
            "return [mozInnerScreenX + box.x + box.width / 2, mozInnerScreenY + box.y + box.height / 2];",
            self.BUTTON,
        )
        (window,) = desktop.windows()
        desktop.pointer("d", "s 30", "u", at=(round(window["at"][0] + x), round(window["at"][1] + y)))
        browser.until("return window.scrollY === 0;", page=True, what="the page is at its top")
        self.assertFalse(over_page(self.BUTTON))

    def test_it_stands_on_what_the_site_has_in_the_corner(self):
        chat = "<div style='position:fixed;right:16px;bottom:16px;width:60px;height:60px;background:red'></div>"
        where = """
            const spot = gBrowser.selectedBrowser.closest(".browserStack").querySelector(arguments[0]);
            const [box, page] = [spot.getBoundingClientRect(), gBrowser.selectedBrowser.getBoundingClientRect()];
            return [page.right - box.right, page.bottom - box.bottom].map(Math.round);
        """
        for body, up in ((LONG, 24), (LONG + chat, 16 + 60 + 12)):
            with self.subTest(up):
                browser.open(desktop.page("corner.html", body))
                self.scroll(8000, 7000)
                eventually(lambda: over_page(self.BUTTON), "the button came")
                time.sleep(0.5)
                self.assertEqual(browser.browser(where, self.BUTTON), [24, up])
        desktop.shot("scroll-to-top-over-chat")

    def test_a_header_that_comes_back_is_cleared_at_any_zoom(self):
        header = "<div id=top style='position:fixed;left:0;right:0;height:38px;background:red'></div>"
        choices = desktop.home / ".config/mars/theme/browser-features.json"
        self.addCleanup(self.choose, choices, None)
        self.choose(choices, "top_center")
        self.addCleanup(browser.browser, "FullZoom.reset();")
        browser.open(desktop.page("header.html", LONG + header))
        for zoom in (1, 2):
            with self.subTest(zoom):
                browser.browser("ZoomManager.setZoomForBrowser(gBrowser.selectedBrowser, arguments[0]);", zoom)
                browser.page("document.getElementById('top').style.top = '-70px';")
                self.scroll(9000, 8000)
                eventually(lambda: over_page(self.BUTTON), "the button came")
                time.sleep(0.5)
                # it comes back in after the button is there
                browser.page("document.getElementById('top').style.top = 0;")
                self.scroll(7950)
                where = """
                    const spot = gBrowser.selectedBrowser.closest(".browserStack").querySelector(arguments[0]);
                    return spot.getBoundingClientRect().y - gBrowser.selectedBrowser.getBoundingClientRect().y;
                """
                clear = 38 * zoom + 12
                eventually(lambda: abs(browser.browser(where, self.BUTTON) - clear) <= 1, "it is clear of the header")

    def test_a_change_in_settings_moves_it_in_a_running_browser(self):
        self.addCleanup(desktop.apply_settings, "")
        where = """
            const spot = gBrowser.selectedBrowser.closest(".browserStack").querySelector(arguments[0]);
            const [box, page] = [spot.getBoundingClientRect(), gBrowser.selectedBrowser.getBoundingClientRect()];
            const isMiddle = Math.abs(box.x + box.width / 2 - page.x - page.width / 2) <= 1;
            return [isMiddle ? "center" : "right", box.y - page.y < page.height / 2 ? "top" : "bottom"];
        """
        self.scroll(9000, 8000)
        eventually(lambda: over_page(self.BUTTON), "the button came")
        for entry, place in (
            ('"top_center"', ["center", "top"]),
            ('"bottom_center"', ["center", "bottom"]),
            ("true", ["right", "bottom"]),
        ):
            with self.subTest(entry):
                desktop.apply_settings(f"[browser.feature]\nscroll_to_top = {entry}\n")
                eventually(lambda: browser.browser(where, self.BUTTON) == place, "the button moved")
        desktop.apply_settings("[browser.feature]\nscroll_to_top = false\n")
        eventually(lambda: not over_page(self.BUTTON), "the button went")
        self.scroll(9000, 8000)
        time.sleep(0.5)
        self.assertFalse(over_page(self.BUTTON))

    def test_it_can_be_somewhere_else_or_nowhere(self):
        choices = desktop.home / ".config/mars/theme/browser-features.json"
        choices.parent.mkdir(parents=True, exist_ok=True)
        self.addCleanup(self.choose, choices, None)
        middle = """
            const spot = gBrowser.selectedBrowser.closest(".browserStack").querySelector(arguments[0]);
            const [box, page] = [spot.getBoundingClientRect(), gBrowser.selectedBrowser.getBoundingClientRect()];
            return [Math.round(box.x + box.width / 2 - page.x - page.width / 2), Math.round(box.y - page.y),
                Math.round(page.bottom - box.bottom)];
        """
        for place, check in (
            ("bottom_center", lambda x, top, bottom: abs(x) <= 1 and bottom == 24),
            ("top_center", lambda x, top, bottom: abs(x) <= 1 and top == 24),
        ):
            with self.subTest(place):
                self.choose(choices, place)
                browser.open(desktop.page("placed.html", LONG))
                self.scroll(8000, 7000)
                eventually(lambda: over_page(self.BUTTON), "the button came")
                time.sleep(0.5)
                spot = browser.browser(middle, self.BUTTON)
                self.assertTrue(check(*spot), spot)
        self.choose(choices, "bottom_center")
        x, _, bottom = browser.browser(middle, self.BUTTON)
        self.assertTrue(abs(x) <= 1 and bottom == 24, "it moves on a page that shows it")
        for off in (False, "none"):
            self.choose(choices, off)
            self.scroll(9000, 8000)
            time.sleep(0.5)
            self.assertFalse(over_page(self.BUTTON))

    def choose(self, file, place):
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(json.dumps({} if place is None else {"scroll_to_top": place}))
        browser.browser(APPLY_CHOICES, str(file))

    def test_it_doesnt_come_back_on_the_way_up(self):
        self.scroll(15000, 14000)
        eventually(lambda: over_page(self.BUTTON), "the button came")
        came_back = browser.browser(
            """
            const stack = gBrowser.selectedBrowser.closest(".browserStack");
            let cameBack = false;
            new MutationObserver(changes => {
                cameBack ||= changes.some(change => change.addedNodes.length > 0);
            }).observe(stack, { childList: true });
            stack.querySelector(arguments[0]).click();
            await new Promise(resolve => setTimeout(resolve, 2500));
            return cameBack;
            """,
            self.BUTTON,
        )
        self.assertFalse(came_back)
        self.assertEqual(browser.page("return window.scrollY;"), 0)


class PullToReload(unittest.TestCase):
    GAP = ".mars-pull-gap"
    # how far down the page is, in the window's pixels
    DOWN = """
        const { selectedBrowser: page } = gBrowser;
        return page.getBoundingClientRect().y - page.closest(".browserStack").getBoundingClientRect().y;
    """

    def show(self, body=LONG):
        browser.open(desktop.page("pull.html", body))
        browser.page("Cu.waiveXrays(window).before = true;")
        time.sleep(RESTED)

    def reloaded(self):
        time.sleep(RELOADS)
        return not browser.page("return Cu.waiveXrays(window).before === true;")

    def rested(self):
        """How far down the page is once the fingers have stopped."""
        eventually(lambda: over_page(self.GAP), "the page is pulled")
        seen = []
        while len(seen) < 6 or len(set(seen[-6:])) > 1:
            seen.append(browser.browser(self.DOWN))
            time.sleep(0.05)
        return seen[-1]

    def closed(self):
        eventually(lambda: not over_page(self.GAP) and browser.browser(self.DOWN) == 0, "the page is back in place")

    def test_letting_go_of_a_long_pull_reloads(self):
        self.show()
        with desktop.fingers_down("f -60 400 40 0"):
            self.assertGreater(self.rested(), 96)
            self.assertTrue(over_page(self.GAP + "[far-enough]"))
            desktop.shot("pulled")
            self.assertFalse(self.reloaded(), "not while the fingers are down")
        self.assertTrue(self.reloaded())
        self.closed()

    def test_the_page_follows_the_fingers_and_waits_with_them(self):
        self.show()
        with desktop.fingers_down("f -20 300 30 0"):
            pulled = self.rested()
            self.assertTrue(20 < pulled < 96, pulled)
            time.sleep(1.5)
            self.assertEqual(browser.browser(self.DOWN), pulled, "a pause isn't the end of it")
        self.closed()
        self.assertFalse(self.reloaded())

    def test_a_pull_in_goes_is_one_pull(self):
        self.show()
        desktop.pointer("f -15 300 30 0", "s 600", "f -15 300 30 0", "s 600", "f -15 300 30 1")
        self.assertTrue(self.reloaded())

    def test_going_back_up_closes_it_and_doesnt_scroll(self):
        self.show()
        desktop.pointer("f -60 300 30 0", "s 200", "f 55 300 30 0", "s 200", "f -1 50 5 1")
        self.assertFalse(self.reloaded())
        self.closed()
        self.assertEqual(browser.page("return window.scrollY;"), 0)
        desktop.pointer("f 60 300 30 1")
        eventually(lambda: browser.page("return window.scrollY;") > 100, "the page scrolls again")

    def test_one_that_fell_short_can_be_caught_on_its_way_back(self):
        self.show()
        desktop.pointer("f -20 300 30 1", "s 150", "f -40 400 40 1")
        self.assertTrue(self.reloaded())
        self.closed()

    def test_one_caught_far_down_and_taken_back_doesnt_reload(self):
        self.show()
        # far, but a flick: it goes back, and is caught on its way
        desktop.pointer("f -100 150 15 1", "s 130", "f -4 60 6 0", "s 300", "f 80 300 30 1")
        self.assertFalse(self.reloaded())
        self.closed()

    def test_a_rest_on_the_first_pull_of_all_is_a_rest(self):
        fresh = Desktop()
        self.addCleanup(fresh.close)
        fresh.browser.open(fresh.page("first.html", LONG))
        fresh.browser.page("Cu.waiveXrays(window).before = true;")
        time.sleep(RESTED)
        with fresh.fingers_down("f -60 400 40 0"):
            time.sleep(2.5)
            self.assertTrue(fresh.browser.page("return Cu.waiveXrays(window).before === true;"))
        time.sleep(RELOADS)
        self.assertFalse(fresh.browser.page("return Cu.waiveXrays(window).before === true;"))

    def test_editors_that_write_the_text_themselves_are_asked_about(self):
        writes = "e.preventDefault(); this.append(e.data ?? '')"
        hidden = "<textarea id=field autocomplete=off style='{}' oninput=\"this.value = ''\"></textarea>"
        for name, editor in {
            "takes the text": f'<div id=field contenteditable onbeforeinput="{writes}"></div>',
            "takes the keys": "<div id=field contenteditable onkeydown='event.preventDefault(); this.append(event.key)'></div>",
            "types in a tiny field": hidden.format("position:absolute;top:80px;width:1px;height:1px"),
            "types off the page": hidden.format("position:absolute;top:80px;left:-9999px"),
            "types unseen": f"<div style='opacity:0'>{hidden.format('')}</div>",
            "types in a cut off field": f"<div style='overflow:hidden;width:3px;height:0'>{hidden.format('width:500px')}</div>",
            "is no search": "<input id=field role=combobox name=research_topic autocomplete=off>",
            "is a text by a search": "<div role=search><textarea id=field autocomplete=off></textarea></div>",
        }.items():
            with self.subTest(name):
                self.show(LONG + editor.replace("e.", "event.") if "beforeinput" in editor else LONG + editor)
                browser.page("document.getElementById('field').focus({ preventScroll: true });")
                browser.type("hello")
                time.sleep(RESTED)
                desktop.pointer(TOUCHPAD_PULL)
                self.assertIn("What you typed here may be lost", eventually(browser.question, "it asked"))
                browser.call("WebDriver:DismissAlert")
                self.closed()

    def test_nothing_to_lose_isnt_asked_about(self):
        for name, field, words in (
            ("a search", "<input id=field role=combobox aria-label='Search the site' autocomplete=off>", "hello"),
            ("sent", "<textarea id=field autocomplete=off></textarea>", "hello"),
            ("a key that writes nothing", "<div id=field tabindex=0>not a field</div>", "h"),
        ):
            with self.subTest(name):
                self.show(LONG + field)
                browser.page("document.getElementById('field').focus({ preventScroll: true });")
                browser.type(words)
                if name == "sent":
                    browser.page("document.getElementById('field').value = '';")
                time.sleep(RESTED)
                desktop.pointer(TOUCHPAD_PULL)
                self.assertTrue(self.reloaded())
                self.closed()

    def test_a_busy_pages_flick_doesnt_wait_for_another_lift(self):
        self.show()
        busy = "const until = performance.now() + 900; setTimeout(() => { while (performance.now() < until); }, 0);"
        browser.page(f"Cu.waiveXrays(window).eval({json.dumps(busy)});")
        desktop.pointer("f -300 120 12 1")
        time.sleep(1.5)
        # a scroll of its own, whose end is no word about the flick
        desktop.pointer("f 1 100 5 1")
        self.assertFalse(self.reloaded())
        self.closed()

    def test_switched_off_while_it_reloads_it_is_put_back(self):
        choices = desktop.home / ".config/mars/theme/browser-features.json"
        choices.parent.mkdir(parents=True, exist_ok=True)

        def choose(words):
            choices.write_text(json.dumps(words))
            browser.browser(APPLY_CHOICES, str(choices))

        self.addCleanup(choose, {})
        self.show()
        desktop.server.waits = 2
        self.addCleanup(setattr, desktop.server, "waits", 0)
        desktop.pointer(TOUCHPAD_PULL)
        eventually(lambda: over_page(self.GAP + "[turning]"), "it is reloading")
        choose({"pull_to_reload": False})
        self.assertFalse(over_page(self.GAP))
        self.assertEqual(browser.browser(self.DOWN), 0)
        time.sleep(3)
        self.assertEqual(browser.browser("return gBrowser.selectedBrowser.style.translate;"), "")

    def test_a_tap_leaves_the_page_scrolling(self):
        self.show()
        browser.press("touch", 0, (500, 300))
        time.sleep(0.3)
        self.assertEqual(browser.page("return window.getComputedStyle(document.body).overflowY;"), "visible")

    def test_a_page_whose_body_has_the_scroll(self):
        for style in ("html,body{height:100%}body{overflow:auto}", "body{overflow-x:hidden}", "html{overflow-y:scroll}"):
            with self.subTest(style):
                self.show(f"<style>{style}</style><div style='height:9000px'>long</div>")
                desktop.pointer("f -60 300 30 0", "s 200", "f 55 300 30 0", "s 200", "f -1 50 5 1")
                self.closed()
                top = "return Math.max(window.scrollY, document.body.scrollTop);"
                self.assertEqual(browser.page(top), 0)
                desktop.pointer("f 60 300 30 1")
                eventually(lambda: browser.page(top) > 100, "the page scrolls again")

    def test_a_question_answered_no_puts_the_page_back(self):
        self.show(LONG + "<input id=field autocomplete=off>")
        browser.page("document.getElementById('field').focus();")
        browser.type("hello")
        time.sleep(RESTED)
        desktop.pointer(TOUCHPAD_PULL)
        eventually(browser.question, "it asked")
        browser.call("WebDriver:DismissAlert")
        self.closed()
        self.assertFalse(self.reloaded())

    def test_fingers_that_go_on_reload_it_once(self):
        address = desktop.page("counted.html", LONG + "<script>sessionStorage.n = 1 + Number(sessionStorage.n ?? 0);</script>")
        browser.open(address)
        time.sleep(RESTED)
        desktop.pointer("f -1500 3000 300 1")
        time.sleep(RELOADS)
        self.assertEqual(browser.page("return window.sessionStorage.n;"), "2")
        self.closed()

    def test_the_page_can_be_pulled_again_after_it(self):
        self.show()
        desktop.pointer(TOUCHPAD_PULL)
        self.assertTrue(self.reloaded())
        self.closed()
        time.sleep(RESTED)
        browser.page("Cu.waiveXrays(window).before = true;")
        desktop.pointer(TOUCHPAD_PULL)
        self.assertTrue(self.reloaded())

    def test_a_slow_site_is_reloaded_once_too(self):
        count = "<script>sessionStorage.n = 1 + Number(sessionStorage.n ?? 0);</script>"
        browser.open(desktop.page("slow.html", LONG + count))
        time.sleep(RESTED)
        desktop.server.waits = 1.5
        self.addCleanup(setattr, desktop.server, "waits", 0)
        desktop.pointer("f -2500 5000 500 1")
        time.sleep(2 + RELOADS)
        self.assertEqual(browser.page("return window.sessionStorage.n;"), "2")

    def test_text_typed_in_an_editors_own_frame_is_asked_about(self):
        whole_page = "<iframe srcdoc='<body>draft'></iframe>" + (
            "<script>onload = () => { frames[0].document.designMode = 'on'; };</script>"
        )
        for editor in ("<iframe srcdoc='<body contenteditable>draft'></iframe>", whole_page):
            with self.subTest(editor[:40]):
                self.show(LONG + editor)
                browser.page("""
                    const frame = document.querySelector("iframe");
                    frame.focus();
                    frame.contentWindow.focus();
                    frame.contentDocument.body.focus();
                """)
                browser.type("hello")
                browser.until(
                    "return document.querySelector('iframe').contentDocument.body.textContent.includes('hello');",
                    page=True, what="it is typed",
                )  # fmt: skip
                time.sleep(RESTED)
                desktop.pointer(TOUCHPAD_PULL)
                self.assertIn("What you typed here may be lost", eventually(browser.question, "it asked"))
                browser.call("WebDriver:DismissAlert")
                self.assertFalse(self.reloaded())

    def test_a_short_pull_or_one_taken_back_doesnt(self):
        for pull in (["f -20 300 20 1"], ["f -60 300 30 0", "f 100 300 30 1"]):
            with self.subTest(pull):
                self.show()
                desktop.pointer(*pull)
                self.assertFalse(self.reloaded())
                eventually(lambda: not over_page(self.GAP), "the arrow left")

    def test_scrolling_up_to_the_top_never_does(self):
        self.show()
        browser.page("window.scrollTo(0, 1500);")
        time.sleep(0.5)
        # the first one gets there, the others come at any pace, two together after a rest
        desktop.pointer(*["f -400 200 20 1", "s 180"] * 3, "s 270", "f -400 200 20 1", "s 1100", *["f -400 200 20 1", "s 400"] * 2)
        self.assertFalse(self.reloaded())

    def test_a_mouse_wheel_never_does(self):
        self.show()
        desktop.pointer("w -15")
        self.assertFalse(self.reloaded())
        self.assertFalse(over_page(self.GAP))

    def test_a_page_that_scrolls_itself_keeps_its_scroll(self):
        list_inside = "<div id=list style='height:900px;overflow:auto{}'><div style='height:5000px'>rows</div></div>"
        scrolled = "<script>document.getElementById('list').scrollTop = 300;</script>"
        for body in (
            LONG + "<style>html{overscroll-behavior-y:contain}</style>",
            LONG + "<script>addEventListener('wheel', e => e.preventDefault(), {passive: false})</script>",
            LONG + "<style>body{overflow:hidden}</style>",
            list_inside.format("") + scrolled,
            list_inside.format(";overscroll-behavior:contain"),
        ):
            with self.subTest(body[-60:]):
                self.show(body)
                desktop.pointer(TOUCHPAD_PULL)
                self.assertFalse(self.reloaded())

    def test_a_flick_and_a_touch_are_no_pull(self):
        for strokes in (
            ["f -300 100 10 1", "s 300", "f -5 20 2 1"],
            ["f -100 180 18 1", "s 300", "f -100 180 18 1"],
        ):
            with self.subTest(strokes):
                self.show()
                desktop.pointer(*strokes)
                self.assertFalse(self.reloaded())

    def test_a_list_at_its_own_top_lets_the_page_be_pulled(self):
        self.show("<div style='height:900px;overflow:auto'><div style='height:5000px'>rows</div></div>")
        desktop.pointer(TOUCHPAD_PULL)
        self.assertTrue(self.reloaded())

    def test_typed_text_is_asked_about(self):
        in_a_component = """<div id=field></div><script>
            field.attachShadow({ mode: "open" }).innerHTML = "<div contenteditable>draft</div>";
        </script>"""
        for field, find in (
            # a list of suggestions takes the first scrolling, to close
            ("<input id=field autocomplete=off>", "document.getElementById('field')"),
            (in_a_component, "document.getElementById('field').openOrClosedShadowRoot.firstChild"),
        ):
            with self.subTest(field):
                self.show(LONG + field)
                browser.page(f"{find}.focus();")
                browser.type("hello")
                browser.until(
                    f"const field = {find}; return (field.value ?? field.textContent).includes('hello');",
                    page=True, what="it is typed",
                )  # fmt: skip
                time.sleep(RESTED)  # focusing it may have scrolled the page
                desktop.pointer(TOUCHPAD_PULL)
                asked = eventually(browser.question, "it asked")
                self.assertIn("What you typed here may be lost", asked)
                desktop.shot("pull-asks")
                browser.call("WebDriver:DismissAlert")
                self.assertFalse(self.reloaded())
                eventually(lambda: not over_page(self.GAP), "the arrow left")

    def test_a_page_too_short_to_scroll(self):
        self.show("<h1>A short page</h1>")
        desktop.pointer(TOUCHPAD_PULL)
        self.assertTrue(self.reloaded())

    def test_a_finger_that_draws_doesnt(self):
        self.show(LONG + "<div style='touch-action:none;width:900px;height:900px'></div>")
        browser.press("touch", 0, *((500, y) for y in range(200, 420, 10)))
        self.assertFalse(self.reloaded())

    def test_a_finger_on_the_screen(self):
        self.show()
        browser.press("touch", 0, *((500, y) for y in range(200, 420, 10)))
        self.assertTrue(self.reloaded())


if __name__ == "__main__":
    unittest.main(verbosity=2)
