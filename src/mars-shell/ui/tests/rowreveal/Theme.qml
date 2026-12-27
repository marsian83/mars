pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    readonly property color accent: "orange"
    function alpha(colour: color, share: real): color { return Qt.alpha(colour, share) }
}
