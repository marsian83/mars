pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: nameRow

    property string name
    property var rename: (name, then) => {}
    property string problem
    property Item pencil: null

    readonly property int nameMost: 40
    readonly property real nameShare: 0.5
    readonly property string passwordDismissed: "denied"

    function begin(): void {
        if (nameEdit.editing)
            return
        problem = ""
        nameEdit.begin(name)
    }
    function save(text: string): var {
        const wanted = text.trim()
        if (wanted === "" || wanted === name)
            return ""
        problem = ""
        rename(wanted, (ok, reply) => nameRow.answered(ok, reply))
        return null
    }
    function say(why: string): void {
        problem = why
    }
    function answered(ok: bool, reply: var): void {
        if (!ok && reply.code === passwordDismissed) {
            nameEdit.cancel()
            return
        }
        nameEdit.resolve(ok ? "" : Format.failure(reply))
        if (nameEdit.editing)
            nameEdit.field.focusField()
    }

    function finished(): void {
        problem = ""
        if (!nameEdit.wasLeft && pencil)
            pencil.forceActiveFocus()
    }

    title: "Name"
    sub: problem !== "" ? problem : nameEdit.waiting ? "Changing it…" : nameEdit.editing ? "Press Enter to save" : "Nearby devices and newly paired phones see this name"
    subError: problem !== ""
    subLines: 2
    busy: nameEdit.waiting
    editAligned: true
    clickable: !nameEdit.editing
    takesKeys: false
    onClicked: begin()
    trail: nameEdit.editing ? null : shownName

    InlineEdit {
        id: nameEdit
        objectName: "about.name"
        row: nameRow
        maxLength: nameRow.nameMost
        commit: text => nameRow.save(text)
        onFailed: why => Qt.callLater(nameRow.say, why)
        onDone: nameRow.finished()
        onEdited: nameRow.problem = ""
    }
    Binding {
        target: nameEdit.field
        property: "enabled"
        value: !nameEdit.waiting
    }
    Component {
        id: shownName
        Row {
            spacing: Tokens.controlGap
            Txt {
                id: nameText
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(implicitWidth, nameRow.width * nameRow.nameShare)
                elide: Text.ElideRight
                text: nameRow.name
                TipHover { text: nameText.truncated ? nameRow.name : ""; cursorShape: Qt.PointingHandCursor }
            }
            GlyphButton {
                objectName: "about.rename"
                anchors.verticalCenter: parent.verticalCenter
                bare: true
                glyph: Tokens.glyphPencil
                glyphSize: Tokens.body
                tip: "Change the name"
                Accessible.name: `Change the name, ${nameRow.name}`
                onClicked: nameRow.begin()
                Component.onCompleted: nameRow.pencil = this
            }
        }
    }
}
