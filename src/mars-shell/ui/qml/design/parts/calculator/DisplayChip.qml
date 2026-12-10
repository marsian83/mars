pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: chip

    property string text
    property string tip
    property bool on: false
    readonly property int padX: 6
    readonly property int padY: 3
    signal clicked()

    implicitWidth: label.implicitWidth + 2 * padX
    implicitHeight: label.implicitHeight + 2 * padY
    Accessible.role: Accessible.Button
    Accessible.name: chip.tip !== "" ? chip.tip : chip.text
    Accessible.onPressAction: chip.clicked()

    Tint {
        width: chip.width
        height: chip.height
        radius: Tokens.pillCorner(height)
        level: hover.hovered ? Tokens.hoverBare : 0
        firm: tap.pressed ? Tokens.selected : 0
    }

    Txt {
        id: label
        anchors.centerIn: parent
        role: "caption"
        num: true
        text: chip.text
        color: chip.on ? Theme.accent : hover.hovered ? Theme.fg : Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }

    TipHover { id: hover; text: chip.tip }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: chip.clicked()
    }
}
