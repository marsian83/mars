pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: opening

    required property string who
    required property string picture
    required property real unit
    required property real widest
    required property bool shown
    readonly property real smallest: 0.8
    readonly property real noteAlpha: 0.72

    implicitWidth: Math.max(photo.width, name.width, note.implicitWidth)
    implicitHeight: note.y + note.implicitHeight

    Spring {
        id: arrival
        feel: Feels.enter
        value: 0
        target: opening.shown ? 1 : 0
    }
    Spring {
        id: noteFade
        feel: Feels.fade
        value: 0
        target: slow.shown ? 1 : 0
    }
    Pending {
        id: slow
        interval: Tokens.lockOpeningNoteMs
        active: opening.shown
    }

    Avatar {
        id: photo
        anchors.horizontalCenter: parent.horizontalCenter
        size: Math.round(opening.unit * Tokens.lockOpeningFace)
        ink: "white"
        name: opening.who
        picture: opening.picture
        scale: opening.smallest + (1 - opening.smallest) * arrival.value
    }
    Txt {
        id: name
        anchors.horizontalCenter: parent.horizontalCenter
        y: photo.height + opening.unit * Tokens.lockOpeningGap
        width: Math.min(implicitWidth, opening.widest)
        elide: Text.ElideRight
        text: opening.who
        color: "white"
        size: opening.unit * Tokens.lockOpeningName
        font.weight: Font.Medium
    }
    Txt {
        id: note
        objectName: "lock.opening"
        anchors.horizontalCenter: parent.horizontalCenter
        y: name.y + name.implicitHeight + opening.unit * Tokens.lockOpeningNoteGap
        opacity: noteFade.value
        text: "Opening desktop…"
        color: Theme.alpha("white", opening.noteAlpha)
        size: opening.unit * Tokens.lockOpeningNote
    }
}
