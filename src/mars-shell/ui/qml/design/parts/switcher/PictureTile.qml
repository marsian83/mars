pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: tile

    required property LiveCapture capture
    required property var window
    required property WindowStill still
    required property bool picked
    required property int pictureHeight
    readonly property real roomWidth: width - 2 * Tokens.pad
    readonly property real share: Math.min(roomWidth / Math.max(window.w, 1), pictureHeight / Math.max(window.h, 1))

    Tint {
        anchors.fill: parent
        radius: Tokens.switcherPictureCorner + Tokens.pad
        firm: tile.picked ? Tokens.selected : 0
        border.width: tile.picked ? Tokens.chosenRing : 0
        border.color: Theme.accent
    }
    Item {
        x: Tokens.pad
        y: Tokens.pad
        width: tile.roomWidth
        height: tile.pictureHeight
        opacity: tile.window.minimized ? Tokens.dockMinimizedAlpha : 1

        WindowPicture {
            anchors.centerIn: parent
            width: Math.round(tile.window.w * tile.share)
            height: Math.round(tile.window.h * tile.share)
            capture: tile.capture
            window: tile.window
            still: tile.still
        }
    }
    WindowTitle {
        anchors.horizontalCenter: parent.horizontalCenter
        y: 2 * Tokens.pad + tile.pictureHeight
        height: Tokens.switcherTileIcon
        role: tile.window.minimized ? "sub" : ""
        iconSize: Tokens.switcherTileIcon
        most: tile.roomWidth
        saysMinimized: false
        window: tile.window
    }
}
