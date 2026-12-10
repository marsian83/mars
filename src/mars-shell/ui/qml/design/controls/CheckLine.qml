pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: line

    property string text
    property bool chosen: false
    signal toggled()

    readonly property int padX: 4
    readonly property int padY: 3

    implicitWidth: check.implicitWidth + row.spacing + words.implicitWidth + 2 * padX
    implicitHeight: row.implicitHeight + 2 * padY
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Space) {
            event.accepted = true
            line.toggled()
        }
    }
    Accessible.role: Accessible.CheckBox
    Accessible.name: line.text
    Accessible.checkable: true
    Accessible.checked: line.chosen
    Accessible.onToggleAction: line.toggled()
    Accessible.onPressAction: line.toggled()

    Tint {
        id: ground
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        level: hover.hovered ? Tokens.hoverBare : 0
        firm: tap.pressed ? Tokens.selected : 0
    }
    Row {
        id: row
        x: line.padX
        y: line.padY
        spacing: Tokens.gap
        RoundCheck {
            id: check
            anchors.verticalCenter: parent.verticalCenter
            chosen: line.chosen
        }
        Txt {
            id: words
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, line.width - 2 * line.padX - x)
            role: "sub"
            elide: Text.ElideRight
            text: line.text
        }
    }
    HoverHandler { id: hover }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: line.toggled()
    }
    FocusRing {
        visible: line.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
}
