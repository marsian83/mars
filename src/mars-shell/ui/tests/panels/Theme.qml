pragma Singleton
import QtQuick

QtObject {
    readonly property color fg: "white"
    readonly property color bg: "black"
    readonly property color surface: "black"
    readonly property color accent: "blue"
    function mix(one: color, other: color, share: real): color { return one }
    function alpha(colour: color, share: real): color { return Qt.alpha(colour, share) }
}
