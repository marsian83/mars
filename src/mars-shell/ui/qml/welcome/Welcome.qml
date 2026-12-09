pragma ComponentBehavior: Bound
import QtQuick
import QtCore

Item {
    id: panel

    readonly property var told: welcomeTopic.data
    readonly property string stage: told.stage ?? ""
    readonly property bool firstLogin: stage === "first"
    readonly property string trying: told.trying ?? ""
    readonly property list<string> tried: told.tried ?? []
    readonly property bool touchpad: inputTopic.data.has_touchpad === true
    readonly property var rows: told.rows ?? []
    readonly property int rowsLeft: told.left ?? 0
    readonly property list<string> keys: ["launcher", "overview", "lens", "shortcuts"]
    readonly property list<string> steps: firstLogin ? ["hello"].concat(Array.from(keys), rows.length > 0 ? ["setup"] : [], ["apps"]) : ["finish"]
    readonly property string step: card.pages.current
    readonly property int index: Math.max(0, steps.indexOf(step))
    readonly property bool onKey: keys.includes(step)
    readonly property bool tryFirst: onKey && !tried.includes(step)
    property bool asked: false
    property string handingOff: ""
    property bool settingsSeen: false
    readonly property bool away: trying !== "" || handingOff !== ""
    readonly property bool thingOpen: trying === "shortcuts" ? settingsWindow.data.open === true && tried.includes("shortcuts")
                                                             : Shell.shown.indexOf(trying) >= 0
    readonly property string folder: String(StandardPaths.writableLocation(StandardPaths.GenericDataLocation)) + "/mars/welcome/"
    readonly property list<string> facts: [
        "A day on Mars is 24 hours and 39 minutes.",
        "Sunsets on Mars are blue.",
        "Olympus Mons is about 22 km high, two and a half times Everest.",
        "Mars is red because its dust is full of iron oxide: rust.",
        "You'd weigh about 38% of your Earth weight on Mars.",
        "A year on Mars lasts 687 Earth days.",
        "Valles Marineris is about 4,000 km long, as wide as the United States.",
        "Phobos is slowly falling toward Mars and will break apart in about 50 million years.",
        "Sunlight takes about 13 minutes to reach Mars.",
        "A dust storm on Mars can cover the whole planet for months."
    ]
    readonly property var abouts: ({
        launcher: { title: "Open anything", line: "Apps, files, settings and quick sums. Just start typing.",
                    caps: ["Super", "Space"], demo: "launcher", hero: [["Super", "Space"]],
                    waiting: "Press Super + Space", opened: "Type an app's name, or a sum like 12*4. Esc when you're done" },
        overview: { title: "See every workspace", line: "All your workspaces side by side. Click one to go there, or press Super and its number from anywhere.",
                    caps: ["Super", "Esc"], demo: "overview", hero: [["Super", "Esc"]],
                    waiting: "Press Super + Esc", opened: "Click one to go there. Esc when you're done" },
        lens: { title: "Circle to search", line: "Draw around anything on screen to find out what it is.",
                caps: ["Super", "A"], demo: "lens", hero: [["Super", "A"]],
                waiting: "Press Super + A, then circle the rover", opened: "Circle the rover, or anything else" },
        shortcuts: { title: "Every shortcut", line: "That's four. Super K shows the rest: search them, watch them move, change any.",
                     caps: ["Super", "K"], demo: "shortcuts", hero: [["Super", "K"]],
                     waiting: "Press Super + K", opened: "Search for one. Close Settings when you're done" },
        phone: { title: "Your phone", line: "", caps: [], waiting: "Pair it in Settings, then come back", opened: "" }
    })
    readonly property var pinchOverview: ({
        title: "See every workspace", line: "Pinch in with four fingers to see them all, spread to go back. Swipe three fingers to move between them.",
        caps: ["Super", "Esc"], demo: "pinch-overview", hero: [["4 fingers", "Pinch"]],
        waiting: "Pinch in with four fingers", opened: "Click one to go there. Esc when you're done"
    })
    readonly property var nothingAbout: ({ title: "", line: "", caps: [], waiting: "", opened: "" })
    property int factAt: 0
    readonly property string fact: facts[factAt % facts.length]

    readonly property bool isOpen: sheet.isOpen
    readonly property bool shown: aside.shown
    readonly property var surfaces: sheet.surfaces.concat([aside])
    readonly property var window: sheet.window
    signal gone()

    function about(key: string): var {
        return key === "overview" && touchpad ? pinchOverview : abouts[key] ?? nothingAbout
    }
    function row(id: string): var {
        return rows.find(entry => entry.id === id) ?? null
    }

    function open(a: var): void {
        asked = true
        show()
    }
    function show(): void {
        if (!asked || stage === "" || sheet.isOpen)
            return
        asked = false
        factAt = Math.floor(Math.random() * facts.length)
        card.pages.startAt(steps[0])
        sheet.open([])
    }
    function close(): void {
        asked = false
        if (!sheet.isOpen)
            return
        const words = card.apps.installingName !== "" ? `${card.apps.installingName} keeps installing. It'll be in your apps.`
                    : firstLogin && rowsLeft > 0 ? "Finish setting up any time in Settings."
                    : ""
        handingOff = ""
        sheet.close()
        Core.call("welcome.close", {}, Core.logged("welcome: close"))
        if (words !== "")
            aside.say(words)
    }
    function toggle(a: var): void {
        sheet.isOpen ? close() : open(a)
    }

    function go(to: int): void {
        if (to < 0 || to >= steps.length || to === index)
            return
        card.pages.step(steps[to], to > index)
    }
    function forward(): void {
        if (index < steps.length - 1)
            go(index + 1)
        else
            close()
    }
    function pressed(event: var): void {
        const k = event.key
        if (k === Qt.Key_Escape) {
            event.accepted = true
            if (!firstLogin)
                close()
            else
                go(index - 1)
        } else if (k === Qt.Key_Return || k === Qt.Key_Enter) {
            event.accepted = true
            if (tryFirst)
                tryKey(step)
            else
                forward()
        } else if (k === Qt.Key_Right && firstLogin) {
            event.accepted = true
            go(index + 1)
        } else if (k === Qt.Key_Left) {
            event.accepted = true
            go(index - 1)
        }
    }

    function tryKey(key: string): void {
        Core.call("welcome.try", { key: key }, Core.logged("welcome: try"))
    }
    function cancelTry(): void {
        Core.call("welcome.try", { key: null }, Core.logged("welcome: cancel the try"))
    }
    function openThing(): void {
        if (trying === "shortcuts")
            Core.call("settings.open", { page: "shortcuts" }, Core.logged("welcome: open shortcuts"))
        else if (trying !== "")
            Shell.dispatch("open", trying, [])
    }
    function closeThing(): void {
        if (trying === "shortcuts")
            cancelTry()
        else if (trying !== "")
            Shell.dispatch("close", trying, [])
    }

    function hideRow(id: string): void {
        Core.call("welcome.hide", { row: id }, Core.logged("welcome: hide a row"))
    }
    function unhideRow(id: string): void {
        Core.call("welcome.unhide", { row: id }, Core.logged("welcome: unhide a row"))
    }
    function linkPhone(): void {
        settingsSeen = false
        handingOff = "phone"
        Core.call("settings.open", { page: "phones", row: "Pair a Phone or Tablet…" }, Core.logged("welcome: open pairing"))
    }
    function backFromHandOff(): void {
        handingOff = ""
        settingsSeen = false
    }
    function followSettings(): void {
        if (handingOff === "")
            return
        if (settingsWindow.data.open === true)
            settingsSeen = true
        else if (settingsSeen)
            backFromHandOff()
    }

    onStepsChanged: if (sheet.isOpen && !steps.includes(step)) card.pages.startAt(steps[0])
    onRowsChanged: if (handingOff !== "" && row(handingOff)?.state === "done") backFromHandOff()

    Topic {
        id: welcomeTopic
        name: panel.asked || sheet.isOpen || aside.shown ? "welcome" : ""
        onChanged: Qt.callLater(panel.show)
    }
    Topic {
        id: inputTopic
        name: welcomeTopic.name !== "" ? "input" : ""
    }
    Topic {
        id: settingsWindow
        name: sheet.isOpen && (panel.handingOff !== "" || panel.trying === "shortcuts") ? "settings.window" : ""
        onChanged: panel.followSettings()
    }

    Sheet {
        id: sheet
        name: "welcome"
        backdropCloses: false
        keyboard: LayerSurface.KeyboardOnDemand
        away: panel.away
        awayTo: Qt.point(0, sheet.screenHeight / 2 - Tokens.osdBottomGap - aside.pillHeight / 2)
        onKeyPressed: event => panel.pressed(event)
        onGone: panel.gone()

        WelcomeCard {
            id: card
            welcome: panel
        }
    }

    WelcomeAside {
        id: aside
        welcome: panel
    }
}
