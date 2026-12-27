pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string prefix
    required property Menu menu
    required property UndoToast toast
    required property string subjectKey
    property var subject: ({})
    property var builtIn: []
    property var own: []
    property string chosen
    property bool edited: false
    property bool undoable: false
    property string problem
    property string renaming
    readonly property string shownKey: pick.shown
    readonly property bool shownIsOwn: own.includes(shownKey)
    readonly property bool shownEdited: edited && !pick.holding
    readonly property string shownName: nameOf(shownKey)
    readonly property int nameMost: 40

    function nameOf(key: string): string {
        return builtIn.find(preset => preset.key === key)?.name ?? key
    }
    function call(verb: string, args: var, then: var): void {
        Core.call(`${prefix}.${verb}`, Object.assign({}, subject, args), (ok, reply) => {
            if (then)
                then(ok, reply)
            else
                row.problem = ok ? "" : Format.failure(reply)
        })
    }
    function callUndoably(verb: string, args: var, words: string, then: var): void {
        call(verb, args, (ok, reply) => {
            row.problem = ok ? "" : Format.failure(reply)
            if (ok && row.undoable && words !== "")
                row.toast.offer(words)
            if (then)
                then(ok, reply)
        })
    }
    function choose(key: string): void {
        const dropped = !shownEdited ? "" : shownKey !== "" ? `Edits to ${shownName} dropped` : "Unsaved settings dropped"
        pick.choose(key, (name, done) => row.callUndoably("preset", { name: name }, dropped, done))
    }
    function reset(): void {
        callUndoably("preset", { name: shownKey }, `${shownName} is back to how it was`, null)
    }
    function update(): void {
        callUndoably("update", { name: shownKey }, `${shownName} updated`, null)
    }
    function forget(name: string): void {
        callUndoably("forget", { name: name }, `${name} deleted`, null)
    }
    function isTaken(name: string): bool {
        return builtIn.map(preset => preset.name).concat(own).some(taken => taken.toLowerCase() === name.toLowerCase())
    }
    function numbered(base: string, number: int): string {
        const ending = ` ${number}`
        return base.slice(0, nameMost - ending.length).trim() + ending
    }
    function freeName(): string {
        const unnumbered = shownName.replace(/ \d+$/, "")
        const base = shownName === "" ? "My Preset" : isTaken(unnumbered) ? unnumbered : shownName
        if (!isTaken(base))
            return base
        let number = 2
        while (isTaken(numbered(base, number)))
            number += 1
        return numbered(base, number)
    }
    function forgetSubject(): void {
        nameEdit.cancel()
        problem = ""
        toast.dismiss()
    }
    function beginNew(): void {
        renaming = ""
        nameEdit.begin("")
        nameEdit.setText(freeName())
        nameEdit.field.selectAll()
    }
    function beginRename(name: string): void {
        renaming = name
        nameEdit.begin(name)
        nameEdit.field.selectAll()
    }
    function commitName(name: string): void {
        const answered = (ok, reply) => nameEdit.resolve(ok ? "" : Format.failure(reply))
        if (renaming !== "")
            call("rename", { name: renaming, to: name }, answered)
        else
            call("save", { name: name }, answered)
    }
    function choiceOf(key: string): var {
        const choice = [nameOf(key), () => row.choose(key)]
        return key === shownKey ? choice.concat("current") : choice
    }
    function openMenu(): void {
        const listed = builtIn.map(preset => choiceOf(preset.key))
        if (own.length > 0)
            listed.push(null, ["Yours", null, "disabled"], ...own.map(name => choiceOf(name)))
        listed.push(null, [shownEdited ? "Save as New…" : "New Preset…", () => Qt.callLater(row.beginNew)])
        if (shownIsOwn) {
            const name = shownKey
            listed.push([`Rename “${name}”…`, () => Qt.callLater(row.beginRename, name)],
                        [`Delete “${name}”`, () => row.forget(name), "danger"])
        }
        menu.held = row
        menu.popup(row, Tokens.pad + menu.minWidth / 2, sep + bodyHeight, listed, "")
    }

    size: "tall"
    title: shownName !== "" ? shownName : "Custom"
    sub: !shownEdited ? (shownIsOwn ? "Yours" : "Built-in") : shownKey !== "" ? "Edited" : "Not saved"
    subTone: shownEdited ? "on" : ""
    editReplacesTitle: true
    clickable: !editing
    takesKeys: true
    spokenTitle: `Preset: ${title}`
    spokenRole: Accessible.ButtonMenu
    onSubjectKeyChanged: forgetSubject()
    onClicked: openMenu()
    onUndoableChanged: if (!undoable) toast.dismiss()
    onVisibleChanged: if (!visible) toast.dismiss()

    titleTrail: Component {
        Glyph {
            text: Tokens.glyphDown
            color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            font.pixelSize: Tokens.secondary
        }
    }
    trail: editing ? namingButtons : shownEdited ? editedButtons : null
    below: problem !== "" ? problemWords : null

    HeldPick { id: pick; inEffect: row.chosen }
    InlineEdit {
        id: nameEdit
        row: row
        leaveCancels: true
        textAlign: 0
        maxLength: row.nameMost
        commit: text => {
            row.commitName(text)
            return null
        }
        onFailed: why => row.problem = why
        onEdited: row.problem = ""
        onDone: row.problem = ""
    }
    Connections {
        target: row.toast
        function onUndone(): void { row.call("undo", {}, null) }
    }
    Component {
        id: namingButtons
        Row {
            spacing: Tokens.controlGap
            Button {
                objectName: "preset.cancel"
                filled: true
                text: "Cancel"
                onClicked: nameEdit.cancel()
            }
            Button {
                objectName: "preset.commit"
                kind: "primary"
                text: row.renaming !== "" ? "Rename" : "Save"
                onClicked: nameEdit.save(false)
            }
        }
    }
    Component {
        id: editedButtons
        Row {
            spacing: Tokens.controlGap
            Button {
                objectName: "preset.reset"
                visible: row.shownKey !== ""
                filled: true
                text: "Reset"
                onClicked: row.reset()
            }
            Button {
                objectName: row.shownIsOwn ? "preset.update" : "preset.new"
                kind: "primary"
                text: row.shownIsOwn ? "Update" : "Save as New…"
                onClicked: row.shownIsOwn ? row.update() : row.beginNew()
            }
        }
    }
    Component {
        id: problemWords
        Txt {
            role: "danger"
            wrapMode: Text.Wrap
            text: row.problem
        }
    }
}
