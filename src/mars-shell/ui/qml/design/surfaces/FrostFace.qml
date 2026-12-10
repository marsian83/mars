pragma ComponentBehavior: Bound
import QtQuick

Rectangle {
    color: Qt.rgba(0, 0, 0, Tokens.scrimAlpha)
    BlurArea { anchors.fill: parent }
}
