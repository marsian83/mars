pragma ComponentBehavior: Bound
import QtQuick

AppWindow {
    id: term
    name: "terminal"
    title: "Terminal"
    Component.onCompleted: {
        fitToFocusedOutput(Qt.size(820, 500), Qt.size(420, 260), 0.8, Qt.size(0, 0))
        shown = true
    }

    readonly property int padding: 14
    readonly property int fontPx: 13

    Rectangle {
        anchors.fill: parent
        radius: Tokens.window
        color: Theme.role("terminal_bg")
        opacity: 0.82
    }

    TerminalView {
        anchors.fill: parent
        anchors.margins: term.padding
        focus: true
        colours: Array.from({ length: 16 }, (_, index) => String(Theme.role("terminal_" + index)))
        foreground: Theme.role("terminal_fg")
        background: Theme.role("terminal_bg")
        cursorColor: Theme.role("terminal_cursor")
        fontFamily: Tokens.fontMono
        pixelSize: term.fontPx
    }
}
