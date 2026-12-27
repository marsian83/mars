pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: label

    property string text
    property bool on: false
    property bool alignRight: false
    signal picked()

    implicitWidth: words.implicitWidth + 2 * Tokens.controlGap
    implicitHeight: words.implicitHeight + Tokens.controlGap
    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: `Sort by ${label.text}`
    Accessible.checkable: true
    Accessible.checked: label.on
    Accessible.onPressAction: label.picked()
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            label.picked()
        }
    }

    Tint {
        id: ground
        x: words.x - Tokens.controlGap
        width: words.width + 2 * Tokens.controlGap
        height: label.height
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        level: hover.hovered ? Tokens.hoverBare : 0
    }
    Row {
        id: words
        x: label.alignRight ? label.width - width : Tokens.controlGap
        anchors.verticalCenter: parent.verticalCenter
        layoutDirection: label.alignRight ? Qt.RightToLeft : Qt.LeftToRight
        Txt {
            role: label.on ? "strong" : "sub"
            size: Tokens.secondary
            text: label.text
        }
        Glyph {
            anchors.verticalCenter: parent.verticalCenter
            width: Tokens.chevronWidth
            horizontalAlignment: Text.AlignHCenter
            opacity: label.on ? 1 : 0
            text: Tokens.glyphDown
            font.pixelSize: Tokens.secondary
            color: Theme.fg
        }
    }

    HoverHandler { id: hover }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: label.picked() }

    FocusRing {
        visible: label.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
}
