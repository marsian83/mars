pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: marks

    required property var windows
    readonly property color ink: Theme.alpha(Theme.fg, Tokens.glyphAlpha)

    spacing: Tokens.dockMarkGap

    Repeater {
        model: Math.min(marks.windows.length, Tokens.dockMarksMost)

        RoundedBox {
            required property int index
            readonly property var window: marks.windows[index] ?? ({})
            readonly property color tone: window.focused ? Theme.accent : marks.ink

            width: window.focused ? Tokens.dockMarkFocusedWidth : Tokens.dockMarkWidth
            height: Tokens.dockMarkHeight
            radius: height / 2
            color: window.minimized ? "transparent" : tone
            border.width: window.minimized ? Tokens.dockMarkRing : 0
            border.color: tone
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            Behavior on width {
                enabled: !Tokens.reducedMotion
                NumberAnimation { duration: Tokens.stateMs }
            }
        }
    }
}
