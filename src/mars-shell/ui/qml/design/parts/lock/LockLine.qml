pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: line

    required property LockNotes notes
    required property real textSize
    required property real widest
    readonly property bool awake: notes.awakeBecause !== ""
    readonly property real markGap: 0.5
    readonly property real iconGap: 0.25
    readonly property real iconScale: 1.2
    readonly property int iconsMost: 5
    readonly property int iconSize: Math.round(textSize * iconScale)
    readonly property int markSize: Math.round(textSize)
    readonly property real widestText: awake ? widest - markSize - spacing : widest

    spacing: textSize * markGap

    CoffeeCup {
        visible: line.awake && line.notes.awakeIcon === ""
        anchors.verticalCenter: parent.verticalCenter
        size: line.markSize
        color: "white"
    }
    ThemeIcon {
        visible: line.awake && line.notes.awakeIcon !== ""
        anchors.verticalCenter: parent.verticalCenter
        name: line.notes.awakeIcon
        size: line.markSize
    }
    Row {
        Txt {
            width: Math.min(implicitWidth, line.widestText - whole.implicitWidth)
            elide: Text.ElideRight
            text: line.notes.awakeBecause
            color: "white"
            size: line.textSize
        }
        Row {
            id: whole
            Txt {
                text: line.notes.awakeEnd
                color: "white"
                size: line.textSize
            }
            Row {
                id: senders
                anchors.verticalCenter: parent.verticalCenter
                spacing: line.textSize * line.iconGap
                rightPadding: line.notes.apps.length > 0 ? line.spacing : 0
                Repeater {
                    model: line.notes.apps.slice(0, line.iconsMost)
                    AppIcon {
                        required property string modelData
                        name: modelData
                        glyph: Tokens.glyphBell
                        size: line.iconSize
                    }
                }
            }
            Txt {
                text: line.notes.countWords
                color: "white"
                size: line.textSize
            }
        }
    }
}
