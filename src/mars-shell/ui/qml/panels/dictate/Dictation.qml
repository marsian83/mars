pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: win
    name: "dictation"
    title: "Dictation"
    implicitWidth: Tokens.dictationWidth
    implicitHeight: Tokens.dictationHeight

    readonly property bool isOpen: shown
    signal gone()
    onShownChanged: if (!shown) gone()
    function open(a: var): void {
        const tab = a && a.length ? a[0] : ""
        if (tabs.map(t => t[0]).indexOf(tab) >= 0)
            current = tab
        if (shown)
            raise()
        else
            historyPage.toTop()
        shown = true
        Shell.setShown(name, true)
    }

    readonly property var tabs: [["history", "History"], ["words", "Words"], ["snippets", "Snippets"], ["settings", "Settings"]]
    property string current: "history"
    readonly property var switches: [
        ["While You Talk", [
            ["live", "Type as you talk", "Words go into the field while you speak"],
            ["hands_free", "Double-tap for hands-free", "Keeps listening until you press the key again"],
            ["pill", "Show the pill", "Off: a plain line of text instead"]]],
        ["Cleanup and Learning", [
            ["cleanup", "Clean up corrections and lists", "“No, six” fixes what came before; a 2.3 GB model, loaded only when needed"],
            ["learn", "Learn from your fixes", "A misheard word you fix right after dictating is written your way from then on"]]]]
    readonly property var lowerChoices: [["speakers", "On speakers"], ["always", "Always"], ["never", "Never"]]
    readonly property var unloadChoices: [5, 30, 120].map(minutes => [minutes, Format.duration(minutes * 60)]).concat([[0, "Never"]])

    readonly property bool setupKnown: setupTopic.ready
    readonly property bool ready: setupKnown && setupTopic.data.state === "ready"
    readonly property string cleanupOff: setupTopic.data.cleanup_off ?? ""
    readonly property var gpuSupport: setupTopic.data.gpu_support ?? null
    readonly property var settings: settingsTopic.data
    readonly property var history: historyTopic.list
    readonly property var words: wordsTopic.list
    readonly property var snippets: snippetsTopic.list
    property string copied: ""

    Topic { id: setupTopic; name: win.shown ? "dictate.setup" : "" }
    Topic { id: settingsTopic; name: win.shown && win.ready ? "dictate.settings" : "" }
    Topic { id: historyTopic; name: win.shown && win.ready ? "dictate.history" : "" }
    Topic { id: wordsTopic; name: win.shown && win.ready ? "dictate.words" : "" }
    Topic { id: snippetsTopic; name: win.shown && win.ready ? "dictate.snippets" : "" }

    function cmd(verb: string, args: var, then: var): void {
        Core.call(verb, args, (ok, r) => {
            Core.logged(`dictation: ${verb}`)(ok, r)
            if (then)
                then(ok, r)
        })
    }
    function setSetting(key: string, value: var, then: var): void { cmd("dictate.setting", { key: key, value: value }, then) }
    function clearHistory(item: Item): void {
        confirmMenu.confirm(item, "Clear All", "Clear all dictation history?", () => cmd("dictate.history_clear", {}, null))
    }
    Menu { id: confirmMenu }
    Timer { id: copiedTimer; interval: Tokens.copiedMs; onTriggered: win.copied = "" }

    component Removable: SettingsRow {
        id: removable
        signal removed()
        size: "tall"
        trail: Component {
            Button { kind: "icon"; glyph: Tokens.glyphClose; onClicked: removable.removed() }
        }
    }
    component SettingSwitch: SwitchRow {
        id: settingSwitch
        size: "tall"
        values: win.settings
        act: (change, done) => win.setSetting(settingSwitch.key, change[settingSwitch.key], done)
        enabled: win.settings[settingSwitch.key] !== undefined
    }
    component ChoiceRow: SettingsRow {
        id: choiceRow
        required property string key
        required property var options
        size: "tall"
        trail: Component {
            PillRow {
                choices: choiceRow.options.map(option => ({ key: option[0], name: option[1] }))
                chosen: win.settings[choiceRow.key] ?? null
                act: (key, done) => win.setSetting(choiceRow.key, key, done)
            }
        }
    }

    Item {
        width: win.width
        height: win.height

        WindowTabs {
            id: topBar
            title: "Dictation"
            tabs: win.ready ? win.tabs : []
            current: win.current
            onPicked: key => win.current = key
        }

        Item {
            visible: win.setupKnown && !win.ready
            y: topBar.height
            width: win.width
            height: win.height - topBar.height
            DictationSetup {
                anchors.verticalCenter: parent.verticalCenter
                told: setupTopic.data
            }
        }

        Item {
            visible: win.ready
            width: win.width
            height: win.height

            WindowListPage {
                id: historyPage
                current: win.current === "history"
                below: topBar.height
                windowWidth: win.width
                windowHeight: win.height
                model: win.history
                header: Column {
                    width: historyPage.width
                    LineAction {
                        visible: win.settings.history === false
                        text: "History is off: nothing new is kept."
                        action: "Turn On"
                        onActed: win.setSetting("history", true, null)
                    }
                }
                delegate: Column {
                    id: entry
                    required property var modelData
                    required property int index
                    readonly property bool startsDay: index === 0 || win.history[index - 1].day !== modelData.day
                    width: historyPage.width
                    Header { visible: entry.startsDay; first: entry.index === 0; text: entry.modelData.day ?? "" }
                    Removable {
                        indent: true
                        titleLines: Tokens.historyLines
                        title: entry.modelData.text
                        iconNames: entry.modelData.icons && entry.modelData.icons.length ? entry.modelData.icons : null
                        lead: entry.modelData.icons && entry.modelData.icons.length ? "" : Tokens.glyphMic
                        sub: win.copied === entry.modelData.id ? "Copied" : (entry.modelData.sub ?? "")
                        subTone: win.copied === entry.modelData.id ? "on" : ""
                        tip: "Click to copy"
                        clickable: true
                        onClicked: {
                            win.cmd("dictate.copy", { text: entry.modelData.text }, null)
                            win.copied = entry.modelData.id
                            copiedTimer.restart()
                        }
                        onRemoved: win.cmd("dictate.forget", { t: entry.modelData.t }, null)
                    }
                }
                footer: Column {
                    width: historyPage.width
                    EmptyState {
                        visible: win.history.length === 0
                        glyph: Tokens.glyphHistory
                        text: "Nothing dictated in the last 7 days"
                    }
                    LineAction {
                        id: clearLine
                        visible: win.history.length > 0
                        footer: true
                        text: "Kept 7 days, on this laptop only."
                        action: "Clear History"
                        onActed: win.clearHistory(clearLine.control)
                    }
                }
            }

            WindowPage {
                current: win.current === "words"
                below: topBar.height
                windowWidth: win.width
                windowHeight: win.height
                Header { first: true; text: "Add a Word" }
                PairAdder { first: "Heard as (Judie)"; second: "Written as (Judy)"; onAdded: (heard, meant) => win.cmd("dictate.word_add", { heard: heard, meant: meant }, null) }
                Footer { text: "Names and words it gets wrong for you. Fix one right after a dictation and it's learned; or select your fix and press Ctrl+Alt+Copilot." }
                Header { text: "Your Words" }
                Group {
                    width: parent.width
                    visible: win.words.length > 0
                    Repeater {
                        model: win.words
                        Removable {
                            required property var modelData
                            title: modelData.meant
                            sub: `heard as “${modelData.id}”`
                            onRemoved: win.cmd("dictate.word_remove", { heard: modelData.id }, null)
                        }
                    }
                }
                EmptyState { visible: win.words.length === 0; text: "None yet" }
            }

            WindowPage {
                current: win.current === "snippets"
                below: topBar.height
                windowWidth: win.width
                windowHeight: win.height
                Header { first: true; text: "Add a Snippet" }
                PairAdder { first: "Say (my email)"; second: "Puts in (\\n for a new line)"; onAdded: (phrase, text) => win.cmd("dictate.snippet_add", { phrase: phrase, text: text }, null) }
                Footer { text: "Say the phrase on its own, as a whole sentence, and the text goes in instead. In a longer sentence it's just words." }
                Header { text: "Your Snippets" }
                Group {
                    width: parent.width
                    visible: win.snippets.length > 0
                    Repeater {
                        model: win.snippets
                        Removable {
                            required property var modelData
                            title: `“${modelData.id}”`
                            sub: String(modelData.text).replace(/\n/g, " ↵ ")
                            onRemoved: win.cmd("dictate.snippet_remove", { phrase: modelData.id }, null)
                        }
                    }
                }
                EmptyState { visible: win.snippets.length === 0; text: "None yet" }
            }

            WindowPage {
                id: settingsPage
                current: win.current === "settings"
                below: topBar.height
                windowWidth: win.width
                windowHeight: win.height
                GpuSupport { id: gpuSupportPart; gpu: win.gpuSupport; seeing: win.shown && win.ready && settingsPage.current }
                Repeater {
                    model: win.switches
                    Column {
                        id: section
                        required property var modelData
                        required property int index
                        width: settingsPage.width
                        Header { first: section.index === 0 && !gpuSupportPart.visible; text: section.modelData[0] }
                        Group {
                            width: parent.width
                            Repeater {
                                model: section.modelData[1]
                                SettingSwitch { required property var modelData; key: modelData[0]; title: modelData[1]; sub: modelData[2] }
                            }
                            ChoiceRow { visible: section.index === 0; key: "lower"; options: win.lowerChoices; title: "Lower other sound"; sub: "So the mic doesn't hear it; headphones don't need it" }
                        }
                        LineAction {
                            visible: section.modelData[1].some(row => row[0] === "cleanup") && win.cleanupOff !== "" && win.settings.cleanup !== false
                            footer: true
                            text: `Cleanup is off: ${win.cleanupOff}.`
                            action: "Test Again"
                            onActed: win.cmd("dictate.retest", {}, null)
                        }
                    }
                }
                Header { text: "Privacy and Memory" }
                Group {
                    width: parent.width
                    SettingSwitch { key: "history"; title: "Keep history"; sub: "7 days, on this laptop only" }
                    ChoiceRow { key: "unload_after"; options: win.unloadChoices; title: "Free memory when unused"; sub: "Speech to text takes ~1 GB; it's back in ~3 s" }
                }
                Footer { text: "Changes count from your next dictation." }
            }
        }
    }
}
