pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    property string editedId
    property string runs: "app"
    property string chosenApp
    property list<string> keys
    property list<string> caps
    property bool recording: false
    property bool sending: false
    property int openings: 0
    property int nameAsks: 0
    property string notice
    readonly property bool target: runs === "app" ? chosenApp !== "" : commandLine.text.trim() !== ""
    readonly property bool filled: shortcutName.text.trim() !== "" && target && keys.length > 0
    signal saved(var reply)

    function begin(): void {
        fill("", "", "app", "", "", [], [])
    }
    function change(binding: var): void {
        const added = binding.added
        fill(binding.id, added.name, added.app !== undefined ? "app" : "command", added.app ?? "", added.command ?? "",
             binding.keys, binding.combos[0] ?? [])
    }
    function fill(id: string, name: string, kind: string, app: string, line: string, combos: list<string>, shownCaps: list<string>): void {
        editedId = id
        runs = kind
        chosenApp = app
        keys = combos
        caps = shownCaps
        recording = false
        sending = false
        ++openings
        ++nameAsks
        notice = ""
        shortcutName.setText(name)
        commandLine.setText(line)
        apps.load("handlers.all")
        open()
    }
    function choose(app: var): void {
        chosenApp = app.id
        if (shortcutName.text.trim() === "")
            shortcutName.setText(app.name)
    }
    function askName(modifiers: var, keycode: int): void {
        const asked = { modifiers: modifiers, keycode: keycode }
        if (editedId !== "")
            asked.id = editedId
        const ask = ++nameAsks
        Core.call("hypr.shortcut_name", asked, (ok, reply) => dialog.nameAnswered(ask, ok, reply))
    }
    function nameAnswered(ask: int, ok: bool, reply: var): void {
        if (ask !== nameAsks || !recording)
            return
        if (!ok || reply.refused) {
            notice = ok ? reply.sentence : Format.failure(reply)
            return
        }
        notice = ""
        keys = [reply.keys]
        caps = reply.caps
        recording = false
    }
    function startRecording(): void {
        ++nameAsks
        notice = ""
        recording = true
    }
    function stopRecording(): void {
        ++nameAsks
        notice = ""
        recording = false
    }
    function submit(): void {
        if (!filled || sending)
            return
        sending = true
        notice = ""
        const asked = Object.assign({ name: shortcutName.text.trim(), keys: Array.from(keys) },
                                    runs === "app" ? { app: chosenApp } : { command: commandLine.text.trim() })
        if (editedId !== "")
            asked.id = editedId
        const opening = openings
        Core.call("hypr.shortcut_add", asked, (ok, reply) => dialog.answered(opening, ok, reply))
    }
    function answered(opening: int, ok: bool, reply: var): void {
        if (opening === openings)
            settle(ok, reply)
        if (ok)
            saved(reply)
    }
    function settle(ok: bool, reply: var): void {
        sending = false
        if (ok) {
            close()
            return
        }
        notice = Format.failure(reply)
        shake()
    }

    title: editedId === "" ? "Add shortcut" : "Edit shortcut"
    firstFocus: shortcutName
    onDismissed: stopRecording()

    Field {
        id: shortcutName
        width: parent.width
        placeholder: "Name"
        enabled: !dialog.sending
    }
    Segmented {
        Accessible.name: "What it does"
        choices: [{ key: "app", name: "Open an app" }, { key: "command", name: "Run a command" }]
        chosen: dialog.runs
        enabled: !dialog.sending
        onPicked: key => dialog.runs = key
    }
    AppPickList {
        id: apps
        visible: dialog.runs === "app"
        width: parent.width
        enabled: !dialog.sending
        chosen: dialog.chosenApp
        onPicked: app => dialog.choose(app)
    }
    Field {
        id: commandLine
        visible: dialog.runs === "command"
        width: parent.width
        placeholder: "Command"
        mono: true
        enabled: !dialog.sending
        onAccepted: dialog.submit()
    }
    Item {
        width: parent.width
        implicitHeight: Math.max(keysLabel.implicitHeight, keysControls.implicitHeight)
        Txt {
            id: keysLabel
            anchors.verticalCenter: parent.verticalCenter
            text: "Keys"
        }
        Row {
            id: keysControls
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Tokens.controlGap
            KeyRecorder {
                anchors.verticalCenter: parent.verticalCenter
                recording: dialog.recording
                caps: dialog.caps
                onPressed: (modifiers, keycode) => dialog.askName(modifiers, keycode)
                onCancelled: dialog.stopRecording()
            }
            Button {
                visible: !dialog.recording
                anchors.verticalCenter: parent.verticalCenter
                text: dialog.keys.length > 0 ? "Change" : "Record"
                filled: true
                enabled: !dialog.sending
                onClicked: dialog.startRecording()
            }
        }
    }
    Txt {
        width: parent.width
        visible: dialog.notice !== ""
        role: "danger"
        wrapMode: Text.Wrap
        text: dialog.notice
    }

    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            kind: "primary"
            text: dialog.editedId === "" ? "Add" : "Save"
            enabled: dialog.filled && !dialog.sending && !dialog.recording
            onClicked: dialog.submit()
        }
    ]
}
