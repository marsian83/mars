pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: statusEmoji

    property string emoji
    property string picture
    property string tip
    property int size: Tokens.statusEmoji

    readonly property int drawn: Math.round(size * Tokens.emojiScale * TextZoom.factor)
    readonly property bool pictured: picture !== ""
    readonly property bool shown: pictured || (emoji !== "" && !emoji.startsWith(":"))

    visible: shown
    implicitWidth: shown ? (pictured ? drawn : glyph.implicitWidth) : 0
    implicitHeight: drawn

    Text {
        id: glyph
        visible: !statusEmoji.pictured
        anchors.verticalCenter: parent.verticalCenter
        text: statusEmoji.emoji
        font.family: Tokens.fontEmoji
        font.pixelSize: statusEmoji.drawn
        renderType: Text.NativeRendering
    }
    Image {
        visible: statusEmoji.pictured
        anchors.fill: parent
        source: Shell.fileUrl(statusEmoji.picture)
        sourceSize: Qt.size(Math.ceil(statusEmoji.drawn * Shell.devicePixelRatio(statusEmoji)), Math.ceil(statusEmoji.drawn * Shell.devicePixelRatio(statusEmoji)))
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        smooth: true
        mipmap: true
    }
    TipHover { text: statusEmoji.tip }
}
