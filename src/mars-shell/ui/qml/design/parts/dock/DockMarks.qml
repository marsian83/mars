pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: marks

    required property var windows
    readonly property color ink: Theme.alpha(Theme.fg, Tokens.glyphAlpha)

    spacing: Tokens.dockMarkGap

    Repeater {
        model: marks.windows.slice(0, Tokens.dockMarksMost)

        RoundedBox {
            required property var modelData
            readonly property color tone: modelData.focused ? Theme.accent : marks.ink

            width: modelData.focused ? Tokens.dockMarkFocusedWidth : Tokens.dockMarkWidth
            height: Tokens.dockMarkHeight
            radius: height / 2
            color: modelData.minimized ? "transparent" : tone
            border.width: modelData.minimized ? Tokens.dockMarkRing : 0
            border.color: tone
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
    }
}
