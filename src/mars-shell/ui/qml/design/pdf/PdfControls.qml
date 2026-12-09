pragma ComponentBehavior: Bound
import QtQuick

Glass {
    id: controls

    required property real zoom
    required property int current
    required property int count
    property bool listShown: false
    signal zoomedBy(int steps)
    signal fitted()
    signal listToggled()

    pill: true
    packed: true
    padded: true
    ground: 1

    Row {
        id: line
        spacing: Tokens.controlGap
        Button {
            kind: "icon"
            glyph: Tokens.glyphMinus
            tip: "Zoom out (−)"
            activeFocusOnTab: false
            onClicked: controls.zoomedBy(-1)
        }
        Button {
            anchors.verticalCenter: parent.verticalCenter
            text: `${Math.round(controls.zoom * 100)}%`
            tip: "Fit the width (0)"
            activeFocusOnTab: false
            onClicked: controls.fitted()
        }
        Button {
            kind: "icon"
            glyph: Tokens.glyphPlus
            tip: "Zoom in (+)"
            activeFocusOnTab: false
            onClicked: controls.zoomedBy(1)
        }
        Txt {
            anchors.verticalCenter: parent.verticalCenter
            leftPadding: Tokens.controlGap
            rightPadding: Tokens.controlGap
            role: "sub"
            num: true
            text: `${controls.current + 1} of ${controls.count}`
        }
        Button {
            visible: controls.count > 1
            kind: "icon"
            glyph: Tokens.glyphListView
            checked: controls.listShown
            tip: controls.listShown ? "Hide the pages" : "Show the pages"
            activeFocusOnTab: false
            onClicked: controls.listToggled()
        }
    }
}
