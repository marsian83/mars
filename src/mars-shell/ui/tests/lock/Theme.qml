pragma Singleton
import QtQuick

QtObject {
    function alpha(color: color, share: real): color { return Qt.rgba(color.r, color.g, color.b, share) }
}
