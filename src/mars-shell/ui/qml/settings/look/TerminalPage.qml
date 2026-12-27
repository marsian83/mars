pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var offered: promptsTopic.data
    readonly property var terminal: terminalTopic.data
    readonly property var prompts: offered.prompts ?? []
    readonly property string shell: offered.shell ?? ""
    readonly property var terminalApp: (defaultsTopic.data.roles ?? []).find(role => role.role === "terminal")?.app ?? null
    readonly property bool ghostty: terminalApp === null || terminalApp.id === "com.mitchellh.ghostty.desktop"
    readonly property bool known: promptsTopic.ready && terminalTopic.ready && linesTopic.ready && defaultsTopic.ready
    readonly property var missing: linesTopic.data
    readonly property bool ghosttyFollows: ghostty && !missing.terminal
    readonly property bool shellFollows: !missing.zsh && (shell !== "bash" || ghostty && !missing.bash)
    readonly property bool promptsOffered: prompts.length > 0 && shellFollows
    readonly property string shownPromptId: promptPick.shown ?? ""
    readonly property var shownPrompt: prompts.find(prompt => prompt.id === shownPromptId) ?? null
    readonly property bool previewShown: known && promptsOffered && shownPrompt !== null
    readonly property real previewTop: Math.max(headTop, promptPage.bodyTop)
    readonly property bool typingChoices: shellFollows && (shell === "zsh" || shell === "fish")
    readonly property bool promptsNeedGhostty: shell === "bash" && !shellFollows
    readonly property string ghosttyWords: ghosttyFollows ? "Prompts need" : `${promptsNeedGhostty ? "Prompts, text size" : "Text size"}, cursor and copying need`
    readonly property var ghosttyMissing: ({ file: (missing.terminal ?? missing.bash)?.file ?? "", lines: [...missing.terminal?.lines ?? [], ...missing.bash?.lines ?? []] })
    readonly property string drawnCursor: ghosttyFollows && ["bar", "underline"].includes(cursorPick.shown) ? cursorPick.shown : "block"
    readonly property bool drawnSuggestions: suggestPick.shown !== false
    readonly property bool drawnColours: shell !== "zsh" || colourPick.shown !== false

    function choose(setting: Setting, value: var, done: var): void {
        setting.choose(value, (picked, answered) => page.runFor(setting.key, "terminal.set", { [setting.key]: picked }, (ok, reply) => {
            answered(ok, reply)
            if (done)
                done(ok, reply)
        }))
    }
    function pickPrompt(id: string): void {
        promptPick.choose(id, (prompt, done) => page.run("terminal.prompt", { id: prompt }, done))
    }
    function applying(id: string): bool {
        return promptPick.holds(id)
    }

    component Setting: HeldPick {
        id: setting
        required property string key
        required property var from
        readonly property var values: ({ [setting.key]: setting.shown })
        inEffect: setting.from[setting.key]
    }

    HeldPick { id: promptPick; inEffect: page.terminal.prompt }
    Setting { id: sizePick; from: page.terminal; key: "text_size" }
    Setting { id: cursorPick; from: page.terminal; key: "cursor" }
    Setting { id: blinkPick; from: page.terminal; key: "cursor_blink" }
    Setting { id: suggestPick; from: page.terminal; key: "suggest" }
    Setting { id: colourPick; from: page.terminal; key: "colour" }
    Setting { id: copyPick; from: page.terminal; key: "copy_on_select" }
    Setting { id: rightClickPick; from: page.terminal; key: "right_click" }
    Setting { id: notifyPick; from: page.terminal; key: "notify" }
    Setting { id: afterPick; from: page.terminal; key: "notify_after" }
    Setting { id: askPick; from: page.terminal; key: "ask_before_closing" }

    Topic { id: promptsTopic; name: "terminal.prompts" }
    Topic { id: terminalTopic; name: "terminal" }
    Topic { id: defaultsTopic; name: "handlers.defaults" }
    Topic { id: linesTopic; name: "terminal.lines" }

    listShown: known
    onPromptsOfferedChanged: if (!promptsOffered) showMain()

    head: Item {
        width: parent.width
        height: page.previewShown ? page.previewTop + preview.height - page.headTop : 0
    }
    aside: TerminalPreview {
        id: preview
        visible: page.previewShown
        x: page.inset
        y: page.previewTop
        width: page.contentWidth
        height: implicitHeight
        lines: page.shownPrompt?.lines ?? []
        columns: page.offered.columns ?? 0
        textSize: page.ghosttyFollows ? sizePick.shown ?? "default" : "default"
        cursorShape: page.drawnCursor
        blinking: page.ghosttyFollows && blinkPick.shown === true
        suggestions: page.drawnSuggestions
        colours: page.drawnColours
    }
    subpages: PromptPage {
        id: promptPage
        page: page
        headRoom: page.previewShown ? page.previewTop + preview.height - bodyTop : 0
    }

    PageNote {
        visible: page.offered.listed === false
        bottomPadding: Tokens.pad
        text: `Mars has no prompts for ${page.shell}`
    }
    SettingsGroup {
        visible: page.promptsOffered || page.ghosttyFollows
        SettingsRow {
            visible: page.promptsOffered
            title: "Prompt"
            value: page.shownPromptId
            chevron: true
            clickable: true
            onClicked: page.enter("prompt")
        }
        SegmentedRow {
            visible: page.ghosttyFollows
            title: "Text size"
            choices: [{ key: "small", name: "Small" }, { key: "default", name: "Default" }, { key: "large", name: "Large" }, { key: "larger", name: "Larger" }]
            chosen: sizePick.shown
            act: key => page.choose(sizePick, key, null)
        }
        SegmentedRow {
            visible: page.ghosttyFollows
            title: "Cursor"
            choices: [{ key: "block", name: "Block" }, { key: "bar", name: "Line" }, { key: "underline", name: "Underline" }]
            chosen: cursorPick.shown
            act: key => page.choose(cursorPick, key, null)
        }
        SwitchRow {
            visible: page.ghosttyFollows
            title: "Blinking cursor"
            key: blinkPick.key
            values: blinkPick.values
            act: (change, done) => page.choose(blinkPick, change[blinkPick.key], done)
        }
    }
    PageNote {
        visible: !page.ghostty
        topPadding: Tokens.pad
        text: `${page.ghosttyWords} Ghostty. Your terminal is ${page.terminalApp?.name ?? ""}.`
    }
    MissingLines {
        needing: page.ghosttyWords
        missing: page.ghostty ? page.ghosttyMissing : null
    }
    MissingLines {
        needing: "Prompts, suggestions and coloured commands need"
        where: "at the top of"
        ending: ". Mars’s aliases and Oh My Zsh come with it"
        missing: page.missing.zsh
    }

    Header {
        visible: page.typingChoices
        text: "While you type"
    }
    SettingsGroup {
        visible: page.typingChoices
        SwitchRow {
            title: "Suggest as you type"
            sub: `From what you typed before. The right arrow key takes it.${page.shell === "fish" ? " New terminals follow the switch." : ""}`
            subLines: 2
            key: suggestPick.key
            values: suggestPick.values
            act: (change, done) => page.choose(suggestPick, change[suggestPick.key], done)
        }
        SwitchRow {
            visible: page.shell === "zsh"
            title: "Colour commands"
            sub: "Green when a command exists, red when it doesn’t"
            subLines: 2
            key: colourPick.key
            values: colourPick.values
            act: (change, done) => page.choose(colourPick, change[colourPick.key], done)
        }
    }

    Header {
        visible: page.ghosttyFollows
        text: "Copy and paste"
    }
    SettingsGroup {
        visible: page.ghosttyFollows
        SwitchRow {
            title: "Copy as soon as you select"
            sub: "Ctrl+C copies too"
            key: copyPick.key
            values: copyPick.values
            act: (change, done) => page.choose(copyPick, change[copyPick.key], done)
        }
        SegmentedRow {
            title: "Right-click"
            sub: copyPick.shown === true && rightClickPick.shown === "menu" ? "Also copies the word you click" : ""
            choices: [{ key: "menu", name: "Opens a menu" }, { key: "paste", name: "Pastes" }]
            chosen: rightClickPick.shown
            act: key => page.choose(rightClickPick, key, null)
        }
    }

    Header {
        visible: page.ghosttyFollows
        text: "While a command runs"
    }
    SettingsGroup {
        visible: page.ghosttyFollows
        SwitchRow {
            title: "Tell me when a long command ends"
            sub: "A notification, if you’re in another window"
            subLines: 2
            key: notifyPick.key
            values: notifyPick.values
            act: (change, done) => page.choose(notifyPick, change[notifyPick.key], done)
        }
        SegmentedRow {
            revealed: true
            visible: notifyPick.shown === true
            title: "Long means over"
            choices: [{ key: 10, name: "10 seconds" }, { key: 60, name: "1 minute" }, { key: 300, name: "5 minutes" }]
            chosen: afterPick.shown
            act: key => page.choose(afterPick, key, null)
        }
        SwitchRow {
            title: "Ask before closing"
            sub: "If a command is still running"
            key: askPick.key
            values: askPick.values
            act: (change, done) => page.choose(askPick, change[askPick.key], done)
        }
    }

    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Commands to try"
            sub: "What you can type, with examples"
            chevron: true
            clickable: true
            onClicked: page.run("settings.open", { page: "commands" }, null)
        }
    }
}
