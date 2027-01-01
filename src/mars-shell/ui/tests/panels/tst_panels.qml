import QtQuick
import QtTest

Item {
    id: scene
    width: 400
    height: 600

    Component { id: pollForm; PollForm { width: 300 } }
    Component { id: avatar; Avatar { name: "Alice"; picture: "/home/alice/face #2.png" } }
    Component { id: composeFile; ComposeFile { path: "/home/alice/shot #2 100%.png" } }
    Component { id: statusComposer; StatusComposer { width: 300; height: 500 } }
    Component { id: statusViewer; StatusViewer { width: 300; height: 500 } }
    Component { id: newMail; NewMailPage { service: "Gmail"; draftChat: ""; saver: MailDraft {} } }
    Component {
        id: replyComposer
        Composer {
            chatView: ChatView {
                property bool mail: false
                property bool inReplies: true
                property var chat: ({})
                property var chatState: ({})
                property var pageState: ({})
                property var threadRows: ({ rows: [] })
                function inPlace(extra: var): var { return extra }
                function args(extra: var): var { return extra }
                function placeArgs(extra: var): var { return extra }
            }
        }
    }
    Component { id: threadDetails; ThreadDetails { chatView: ChatView { chat: ({}) } } }
    Component {
        id: otherNetwork
        WifiOtherPage {
            panel: WifiCard {}
            pages: QtObject {
                property string current: "other"
                property int went: 0
                function home(): void { went += 1 }
            }
        }
    }
    Component { id: drives; ExplorerDrives { browser: FileBrowser {} confirm: ConfirmDialog {} } }
    Component {
        id: fileMenu
        FileMenu {
            browser: FileBrowser {
                property var fileVerbs: null
                property var elsewhere: null
                property bool inArchive: false
                property bool canChange: false
                property string mode: "file"
                property string placesMode: "open"
                property var chosenFiles: []
                property var pinned: []
            }
        }
    }
    Component { id: installWifi; InstallWifi {} }

    TestCase {
        name: "Panels"
        when: windowShown

        function init() {
            failOnWarning(/.?/)
            Core.calls = []
            InstallerWifi.end("")
            InstallerWifi.networks = []
        }
        function made(component) {
            const item = createTemporaryObject(component, scene)
            verify(item)
            return item
        }
        function find(item, wanted) {
            if (wanted(item))
                return item
            for (const child of Array.from(item.children)) {
                const found = find(child, wanted)
                if (found)
                    return found
            }
            return null
        }
        function fieldsIn(item) {
            return Array.from(item.children).reduce((all, child) => all.concat(child instanceof Field ? [child] : fieldsIn(child)), [])
        }

        function test_backspace_in_an_empty_poll_option_goes_to_the_one_before() {
            const form = made(pollForm)
            form.open()
            const words = ["Tea", "Water", "Juice"]
            words.forEach((word, i) => fieldsIn(form)[i + 1].type(word))
            const options = fieldsIn(form).slice(1)
            compare(options.map(option => option.text), ["Tea", "Water", "Juice", ""])
            options[2].type("")
            options[2].focusField()
            keyClick(Qt.Key_Backspace)
            compare(form.chosen, ["Tea", "Water"])
            verify(options[1].activeFocus)
        }

        function test_a_photo_with_a_hash_in_its_name_is_shown() {
            const picture = find(made(composeFile), item => item instanceof RoundImage)
            compare(picture.source.toString(), "file:///home/alice/shot %232 100%25.png")
        }

        function test_a_changed_face_in_the_same_file_is_loaded_again() {
            const face = made(avatar)
            const picture = find(face, item => item instanceof RoundImage)
            compare(picture.source.toString(), "file:///home/alice/face %232.png")
            face.pictureRound = 1
            compare(picture.source.toString(), "file:///home/alice/face %232.png?1")
            face.picture = ""
            compare(picture.source.toString(), "")
        }

        function test_a_status_is_posted_once_however_often_post_is_pressed() {
            const composer = made(statusComposer)
            composer.show("WhatsApp", true)
            composer.path = "/home/alice/walk.mp4"
            composer.post()
            composer.post()
            compare(Core.calls.length, 1)
            Core.calls[0].answered(false, { msg: "offline" })
            compare(composer.said, "offline")
            composer.post()
            compare(Core.calls.length, 2)
            composer.show("WhatsApp", true)
            Core.calls[1].answered(true, {})
            verify(composer.visible)
        }

        function test_a_status_held_for_long_goes_on_when_let_go() {
            const viewer = made(statusViewer)
            viewer.show([{ id: "alice", posts: [{ id: "1", kind: "video" }] }], { id: "alice" })
            const stage = find(viewer, item => item instanceof StatusPost)
            stage.width = 200
            stage.height = 200
            mousePress(stage, 100, 100)
            verify(viewer.paused)
            wait(Application.styleHints.mousePressAndHoldInterval + 200)
            verify(viewer.paused)
            mouseRelease(stage, 100, 100)
            verify(!viewer.paused)
            verify(viewer.visible)
        }

        function test_only_files_dropped_on_a_new_mail_are_attached() {
            const page = made(newMail)
            page.attachDropped(["https://example.com/cat.png", "file://server/cat.png"])
            compare(page.files, [])
            verify(page.failure !== "")
            page.attachDropped(["file:///home/alice/shot%20%232.png", "https://example.com/cat.png"])
            compare(page.files, ["/home/alice/shot #2.png"])
            compare(page.failure, "")
        }

        function test_a_reply_that_fails_goes_to_the_chat_too_when_sent_again() {
            const composer = made(replyComposer)
            composer.setText("On my way")
            composer.alsoInChat = true
            composer.send()
            const [sent] = Core.calls
            compare(sent.verb, "inbox.send")
            compare(sent.args.in_chat, true)
            verify(!composer.alsoInChat)
            sent.answered(false, { msg: "offline" })
            compare(composer.typed, "On my way")
            verify(composer.alsoInChat)
        }

        function test_a_file_in_a_reply_goes_only_to_the_replies() {
            const composer = made(replyComposer)
            composer.alsoInChat = true
            composer.attach("/home/alice/cat.png")
            composer.send()
            compare(Core.calls[0].verb, "inbox.send_file")
            compare(Core.calls[0].args.in_chat, false)
        }

        function test_an_invite_link_that_fails_is_offered_again() {
            const details = made(threadDetails)
            const offered = details.linkSaid
            details.copyLink()
            verify(details.linkSaid !== offered)
            details.chatView.asked[0].settled()
            compare(details.linkSaid, offered)
        }

        function test_wps_that_ends_leaves_another_page_alone() {
            const page = made(otherNetwork)
            page.wps()
            page.pages.current = "saved"
            Core.calls[0].answered(true, {})
            compare(page.pages.went, 0)
            page.pages.current = "other"
            page.wps()
            Core.calls[1].answered(true, {})
            compare(page.pages.went, 1)
        }

        function test_an_old_wps_failure_is_gone_when_the_page_starts_over() {
            const page = made(otherNetwork)
            page.wps()
            Core.calls[0].answered(false, { code: "failed", msg: "No router answered" })
            compare(page.wpsError, "No router answered")
            page.reset()
            compare(page.wpsError, "")
        }

        function test_a_phone_is_let_go_as_a_share() {
            const list = made(drives)
            const can = { unmount: true }
            list.eject({ id: "mtp:host=phone", kind: "phone", path: "/run/gvfs/mtp:host=phone", can: can })
            list.eject({ id: "sdb1", kind: "usb", path: "/run/media/usb", can: can })
            compare(Core.calls.map(call => call.verb), ["drives.disconnect", "drives.unmount"])
            compare(Core.calls[0].args.path, "/run/gvfs/mtp:host=phone")
        }

        function test_a_folder_in_the_picker_says_enter_opens_it() {
            const [label] = made(fileMenu).choicesFor({ kind: "folder", name: "Trips", path: "/home/alice/Trips" })[0]
            compare(label, { label: "Open", keys: ["Enter"] })
        }

        function test_a_network_that_fails_says_so_until_another_is_picked() {
            const page = made(installWifi)
            const cafe = { ssid: "Cafe", secure: false, bars: 2, connected: false }
            const home = { ssid: "Home", secure: true, bars: 3, connected: false }
            const said = findChild(page, "installer.wifi.failure")
            InstallerWifi.networks = [home, cafe]
            page.pick(cafe)
            verify(!said.visible)
            InstallerWifi.end("open_failed")
            verify(said.visible)
            compare(said.text, InstallerWords.wifi.open_failed)
            page.pick(home)
            verify(!said.visible)
            page.join("secret")
            InstallerWifi.end("join_failed")
            verify(!said.visible, "a refused password says so under its own field")
            page.stopAsking(page)
            verify(!said.visible)
        }
    }
}
