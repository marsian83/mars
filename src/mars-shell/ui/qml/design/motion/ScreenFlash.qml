pragma ComponentBehavior: Bound
import QtQuick

Rectangle {
    required property string colour
    required property FlashWash wash

    color: Tokens.screenFlashColours[colour]
    border.width: Tokens.screenFlashEdge
    border.color: Qt.darker(color, Tokens.screenFlashEdgeDarker)
    opacity: wash.value
}
