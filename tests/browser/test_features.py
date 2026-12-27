"""The browser features of the startup hook (mars/.local/share/mars/browser/features), in a real
Zen. Run with tests/browser/run."""

import json
import socket
import time
import unittest

from desktop import SCREEN, Desktop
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
        browser.browser("""
            globalThis.marsAlerts = [];
            const id = Services.uuid.generateUUID();
            const factory = { createInstance: () => ({
                QueryInterface: ChromeUtils.generateQI(["nsIAlertsService"]),
                showAlert: alert => marsAlerts.push([alert.title, alert.text]),
            }) };
            Components.manager.QueryInterface(Ci.nsIComponentRegistrar)
                .registerFactory(id, "", "@mozilla.org/alerts-service;1", factory);
        """)
        self.items("p", "Send Page to Pixel")
        said = browser.until("return globalThis.marsAlerts?.length ? marsAlerts : null;", what="it said so")
        self.assertEqual(said, [["Couldn't send to Pixel", "Pixel isn't connected"]])

    def test_devices_are_back_after_mars_core_restarts(self):
        self.link("Pixel")
        desktop.core.stop()
        time.sleep(0.3)
        self.assertEqual(self.items("p"), [])
        desktop.start_core()
        desktop.core.link("Pixel")
        eventually(lambda: desktop.core.clients, "the browser found core again")
        self.assertEqual(self.items("p"), ["Send Page to Pixel"])

    def test_several_devices_are_a_list(self):
        self.link("Pixel", "Tab")
        self.assertEqual(self.items("p", "Tab"), ["Send Page to Device", "Pixel", "Tab"])
        self.assertEqual(self.sent()["key"], "key-Tab")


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
