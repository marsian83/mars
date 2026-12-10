pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: cellItem

    required property Emoji panel
    required property var modelData
    required property int lineStart
    required property real lineHeight
    required property real listWidth
    readonly property int flatIndex: lineStart + modelData.col
    readonly property bool kao: modelData.kind === "kao"
    readonly property bool sticker: modelData.kind === "mix"
    readonly property string stickerPath: sticker ? (panel.stickerPaths[modelData.key] ?? "") : ""
    readonly property bool wantsSticker: sticker && panel.mixesReady && stickerPath === ""
    readonly property real stickerInset: 3
    readonly property bool selected: panel.sel === flatIndex
    readonly property real kaomojiPad: 4

    objectName: "emoji.cell." + flatIndex
    x: kao ? modelData.col * (listWidth / panel.kaoCols) : modelData.col * panel.cell
    width: kao ? listWidth / panel.kaoCols : panel.cell
    height: lineHeight

    RoundedBox {
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        visible: !cellItem.selected
        color: hover.hovered ? Theme.alpha(Theme.fg, Tokens.hoverBare) : Theme.alpha(Theme.fg, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
    }
    RoundedBox {
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        visible: cellItem.selected
        color: Theme.alpha(Theme.fg, Tokens.selected)
    }
    Text {
        visible: cellItem.modelData.kind === "emoji"
        anchors.centerIn: parent
        text: cellItem.modelData.text
        font.family: Tokens.fontEmoji
        font.pixelSize: cellItem.panel.emojiPx
    }
    Image {
        visible: cellItem.sticker
        anchors.fill: parent
        anchors.margins: cellItem.stickerInset
        source: cellItem.stickerPath !== "" ? "file://" + cellItem.stickerPath : ""
        sourceSize: Qt.size(Math.ceil(width * Shell.devicePixelRatio(cellItem)), Math.ceil(height * Shell.devicePixelRatio(cellItem)))
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        smooth: true
        mipmap: true
    }
    onWantsStickerChanged: if (wantsSticker) panel.wantSticker(modelData.key)
    Component.onCompleted: if (wantsSticker) panel.wantSticker(modelData.key)
    Txt {
        visible: cellItem.kao
        anchors.fill: parent
        leftPadding: cellItem.kaomojiPad
        rightPadding: cellItem.kaomojiPad
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideRight
        text: cellItem.modelData.text
    }
    HoverHandler {
        id: hover
        onHoveredChanged: if (hovered && cellItem.panel.stripFor < 0) cellItem.panel.select(cellItem.flatIndex, false)
    }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        id: tapHandler
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onLongPressed: {
            if (cellItem.modelData.kind !== "emoji")
                return
            cellItem.panel.select(cellItem.flatIndex, false)
            cellItem.panel.openStrip()
        }
        onTapped: (eventPoint, button) => {
            cellItem.panel.select(cellItem.flatIndex, false)
            if (button === Qt.RightButton) {
                if (cellItem.modelData.kind === "emoji")
                    cellItem.panel.openStrip()
                return
            }
            cellItem.panel.choose((tapHandler.point.modifiers & Qt.ControlModifier) !== 0,
                                   (tapHandler.point.modifiers & Qt.ShiftModifier) !== 0)
        }
    }
}
