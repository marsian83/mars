pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: button

    property string glyph
    property int glyphSize: Tokens.glyph
    property real glyphAlpha: 1
    property real corner: Tokens.pill
    property bool on: false
    property bool filled: false
    property bool bare: false
    property bool turning: false
    property string tip
    property string tipKeys
    signal clicked()

    readonly property real faded: Tokens.quietAlpha
    readonly property int dartPx: 6
    readonly property real popFrom: 0.72
    readonly property color glyphColor: on ? Theme.bg : Theme.alpha(Theme.fg, !enabled ? faded : bare && !hover.hovered && !tap.pressed ? Tokens.glyphAlpha : glyphAlpha)

    pressed: tap.pressed
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            button.clicked()
        }
    }
    Accessible.role: Accessible.Button
    Accessible.name: button.tip
    Accessible.description: button.tipKeys
    Accessible.onPressAction: if (button.enabled) button.clicked()
    implicitWidth: Tokens.iconButton
    implicitHeight: Tokens.iconButton

    function dart(direction: int): void { mark.dart(direction, dartPx) }
    function pop(): void { mark.pop(popFrom) }
    function settleGlyph(): void { mark.settle() }

    RoundedBox {
        id: body
        width: button.width
        height: button.height
        radius: Math.min(button.corner, height / 2)
        color: button.on ? Theme.fg
             : button.bare ? "transparent"
             : tap.pressed ? Theme.alpha(Theme.fg, (button.filled ? Tokens.fill : 0) + Tokens.selected)
             : hover.hovered && button.enabled ? Theme.alpha(Theme.fg, button.filled ? Tokens.fill + Tokens.hover : Tokens.hoverBare)
             : Theme.alpha(Theme.fg, button.filled ? Tokens.fill : 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }

        Nudge {
            id: mark
            anchors.centerIn: parent
            TurningGlyph {
                turning: button.turning
                text: button.glyph
                font.pixelSize: button.glyphSize
                color: button.glyphColor
                Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            }
        }

        TipHover {
            id: hover
            parent: button.hits
            text: button.tip
            keys: button.tipKeys
            cursorShape: Qt.PointingHandCursor
        }
        TapHandler {
            id: tap
            parent: button.hits
            enabled: button.enabled
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: button.clicked()
        }
    }

    FocusRing {
        visible: button.activeFocus
        around: body
        cornerRadius: body.radius
    }
}
