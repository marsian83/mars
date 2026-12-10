pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: row

    required property var change
    readonly property bool waiting: change.phase === "asking" || change.phase === "failed"
    readonly property bool answered: change.phase === "confirmed" || change.phase === "removed"
    signal chosen(string choice)

    Divider { section: true }
    Txt {
        width: row.width
        role: "strong"
        wrapMode: Text.Wrap
        text: row.change.title
    }
    Item { width: 1; height: Tokens.authLineGap }
    Txt {
        width: row.width
        role: row.change.grave ? "danger" : "sub"
        wrapMode: Text.Wrap
        text: row.change.meaning
    }
    Item { width: 1; height: Tokens.authLineGap }
    Txt {
        width: row.width
        role: row.answered ? "sub" : "caption"
        wrapMode: Text.Wrap
        text: row.answered ? row.change.note ?? "" : Format.recent(row.change.at)
    }
    Item { width: 1; height: Tokens.authStatusAbove; visible: problem.visible }
    Txt {
        id: problem
        visible: !!row.change.error
        width: row.width
        role: "danger"
        wrapMode: Text.Wrap
        text: row.change.error ?? ""
    }
    Item { width: 1; height: Tokens.authButtonsAbove; visible: choices.visible }
    Row {
        id: choices
        visible: !row.answered
        spacing: Tokens.authButtonGap
        readonly property real half: (row.width - spacing) / 2
        Button {
            objectName: "tripwire.undo"
            width: choices.half
            height: Math.max(Tokens.authButtonHeight, implicitHeight)
            filled: true
            text: "Undo"
            enabled: row.waiting
            onClicked: row.chosen("undo")
        }
        Button {
            objectName: "tripwire.confirm"
            width: choices.half
            height: Math.max(Tokens.authButtonHeight, implicitHeight)
            filled: true
            text: "Confirm"
            enabled: row.waiting
            activeFocusOnTab: false
            onClicked: row.chosen("confirm")
        }
    }
}
