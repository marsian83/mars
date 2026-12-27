pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: volume
    property string name
    property string glyph
    property bool muted: false
    property real amount: 0
    property real loudest: 1
    property string shown
    signal moved(real value)
    signal muteClicked()

    readonly property int rowHeight: 48
    readonly property int valueMinWidth: 38
    readonly property real mutedOpacity: 0.5

    width: parent ? parent.width : 0
    height: rowHeight

    Badge {
        objectName: volume.objectName + ".mute"
        x: Tokens.pad
        anchors.verticalCenter: parent.verticalCenter
        clickable: true
        glyph: volume.glyph
        tone: volume.muted ? "" : "on"
        onClicked: volume.muteClicked()
    }
    RowSlider {
        objectName: volume.objectName + ".slider"
        Accessible.name: volume.name
        x: Tokens.textIndent
        width: valueText.x - Tokens.markGap - x
        anchors.verticalCenter: parent.verticalCenter
        from: 0; to: volume.loudest; step: 0.02
        value: Math.min(volume.loudest, volume.amount)
        opacity: volume.muted ? volume.mutedOpacity : 1
        onMoved: v => volume.moved(v)
    }
    Txt {
        id: valueText
        x: parent.width - Tokens.pad - width
        width: Math.max(volume.valueMinWidth, implicitWidth)
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        horizontalAlignment: Text.AlignRight
        num: true
        text: volume.shown
        color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
    }
}
