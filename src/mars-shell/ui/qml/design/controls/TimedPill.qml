pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: timed

    required property Popover panel
    required property Item tapAwayArea
    required property string name
    required property string glyph
    required property string text
    property bool on: false
    property real until: 0
    property string onTip
    property var hourTip: hours => ""
    property string alwaysTip
    readonly property list<int> hours: [1, 2, 4, 8]
    property bool choosing: false

    signal chose(int hours)
    signal turnedOff()

    function choose(hours: int): void {
        choosing = false
        chose(hours)
    }

    spacing: Tokens.timedChoiceGap
    onOnChanged: choosing = false

    Connections {
        target: timed.panel
        function onIsOpenChanged() { if (!timed.panel.isOpen) timed.choosing = false }
        function onKeyPressed(event) {
            if (event.key === Qt.Key_Escape && timed.choosing) {
                timed.choosing = false
                event.accepted = true
            }
        }
    }
    TapHandler {
        parent: timed.tapAwayArea
        enabled: timed.choosing
        onTapped: timed.choosing = false
    }

    PillButton {
        objectName: timed.name
        visible: !timed.choosing
        glyph: timed.glyph
        text: timed.on && timed.until > 0 ? "Until " + Format.until(timed.until) : timed.text
        active: timed.on
        tip: timed.on ? timed.onTip : ""
        onClicked: {
            if (timed.on)
                timed.turnedOff()
            else
                timed.choosing = true
        }
    }
    Reveal {
        open: timed.choosing
        slideRight: false
        keepRoom: false
        onOpenChanged: if (open) wave.run()
        Row {
            id: choices
            spacing: Tokens.timedChoiceGap
            Repeater {
                model: timed.hours
                PillButton {
                    required property int modelData
                    objectName: timed.name + "." + modelData
                    text: modelData + " h"
                    tip: timed.hourTip(modelData)
                    onClicked: timed.choose(modelData)
                }
            }
            PillButton {
                objectName: timed.name + ".always"
                text: "∞"
                tip: timed.alwaysTip
                onClicked: timed.choose(0)
            }
        }
        PopIn { id: wave; row: choices }
    }
}
