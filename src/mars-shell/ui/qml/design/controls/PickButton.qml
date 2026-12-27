pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: button

    required property string name
    property string text
    signal opened()

    function offer(menu: Menu, choices: var): void {
        menu.popup(button, ground.x + ground.width / 2, ground.y + ground.height, choices, "")
    }

    implicitWidth: words.width
    implicitHeight: Tokens.roomyRow
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            button.opened()
        }
    }
    Accessible.role: Accessible.ComboBox
    Accessible.name: `${name}: ${text}`
    Accessible.onPressAction: opened()

    RoundedBox {
        id: ground
        anchors.verticalCenter: parent.verticalCenter
        x: words.x - Tokens.controlGap
        width: words.width + 2 * Tokens.controlGap
        height: Tokens.buttonHeight
        radius: Tokens.controlCorner(height)
        color: Theme.alpha(Theme.fg, hover.hovered ? Tokens.hover : 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    FocusRing {
        visible: button.activeFocus
        around: ground
        cornerRadius: ground.radius
    }
    Row {
        id: words
        x: button.width - width
        height: button.height
        spacing: Tokens.chevronGap
        Txt {
            height: parent.height
            text: button.text
            color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        }
        Glyph {
            height: parent.height
            width: Tokens.chevronWidth
            text: Tokens.glyphChoices
            color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            font.pixelSize: Tokens.secondary
        }
    }
    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: button.opened()
    }
}
