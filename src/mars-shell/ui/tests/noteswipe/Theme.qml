pragma Singleton
import QtQuick

QtObject {
    readonly property color fg: "white"
    readonly property color red: "red"
    readonly property color accent: "blue"
    function alpha(c: color, a: real): color { return Qt.rgba(c.r, c.g, c.b, a) }
}
