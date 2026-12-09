pragma ComponentBehavior: Bound
import QtQuick

Grow {
    id: optional

    property string title
    property string sub
    property string subTone
    property Component subLead: null
    property Component below: null
    property string lead
    property Component leadControl: null
    property bool done: false
    property bool hidden: false
    property string hiddenWords
    property Component action: null
    property bool busy: false
    property bool undoOffered: false
    readonly property bool leadDrawn: leadControl !== null && !done && !hidden
    signal hideAsked()
    signal undone()

    function hide(): void {
        undoOffered = true
        undoWindow.restart()
        hideAsked()
    }

    width: parent ? parent.width : implicitWidth
    open: !hidden || undoOffered
    visible: !folded
    onHiddenChanged: {
        if (hidden)
            return
        undoOffered = false
        undoWindow.stop()
    }

    Timer {
        id: undoWindow
        interval: Tokens.noticeMs
        onTriggered: optional.undoOffered = false
    }

    SettingsRow {
        width: optional.width
        groupItem: optional
        size: optional.hidden ? "" : "tall"
        lead: optional.hidden || optional.leadDrawn ? "" : optional.done ? Tokens.glyphCheck : optional.lead
        leadClass: optional.leadDrawn || optional.hidden ? "" : "badge"
        leadTint: optional.done ? "accent" : ""
        leadControl: optional.leadDrawn ? optional.leadControl : null
        title: optional.hidden ? optional.hiddenWords : optional.title
        titleColor: optional.done || optional.hidden ? Theme.alpha(Theme.fg, Tokens.secondaryAlpha) : Theme.fg
        sub: optional.hidden ? "" : optional.sub
        subTone: optional.subTone
        subLead: optional.hidden ? null : optional.subLead
        below: optional.hidden || optional.done ? null : optional.below
        busy: optional.busy && !optional.hidden && !optional.done
        trail: optional.hidden ? optional.undoing : optional.choosing
    }

    readonly property Component choosing: Component {
        Row {
            spacing: Tokens.controlGap
            Loader {
                anchors.verticalCenter: parent.verticalCenter
                active: optional.action !== null && !optional.done
                sourceComponent: optional.action
            }
            GlyphButton {
                anchors.verticalCenter: parent.verticalCenter
                visible: !optional.done
                glyph: Tokens.glyphClose
                glyphSize: Tokens.secondary
                glyphAlpha: Tokens.secondaryAlpha
                tip: "Not for me"
                onClicked: optional.hide()
            }
        }
    }
    readonly property Component undoing: Component {
        Button {
            text: "Undo"
            onClicked: optional.undone()
        }
    }
}
