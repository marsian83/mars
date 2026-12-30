pragma Singleton
import QtQuick

QtObject {
    readonly property color fg: "white"
    readonly property color bg: "black"
    function alpha(colour: color, share: real): color { return Qt.alpha(colour, share) }
}
