pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: slot
    property var lead: ({})
    property int size: 28
    readonly property int runningDot: 4
    readonly property int runningGap: 2
    readonly property int swatchSize: 20
    readonly property color swatchRing: Qt.rgba(1, 1, 1, 0.35)
    readonly property bool hasIcon: !!(lead && (lead.path || (lead.icons && lead.icons.length)))
    implicitWidth: size
    implicitHeight: size

    AppIcon {
        id: icon
        anchors.fill: parent
        visible: slot.hasIcon
        size: slot.size
        name: slot.lead && slot.lead.path ? slot.lead.path : ""
        names: slot.lead && !slot.lead.path && slot.lead.icons ? slot.lead.icons : null
    }
    RoundedBox {
        visible: slot.hasIcon && !!slot.lead.running
        width: slot.runningDot
        height: slot.runningDot
        radius: width / 2
        x: (slot.size - width) / 2
        y: slot.size + slot.runningGap
        color: Theme.accent
    }
    RoundedBox {
        visible: !slot.hasIcon && !!(slot.lead && slot.lead.swatch)
        anchors.centerIn: parent
        width: slot.swatchSize
        height: slot.swatchSize
        radius: width / 2
        color: visible ? slot.lead.swatch : "transparent"
        border.width: 1
        border.color: slot.swatchRing
    }
    Text {
        visible: !slot.hasIcon && !(slot.lead && slot.lead.swatch) && !!(slot.lead && slot.lead.glyph)
        anchors.centerIn: parent
        text: visible ? slot.lead.glyph : ""
        readonly property bool symbol: !!(slot.lead && slot.lead.symbol)
        color: symbol ? Theme.fg : Theme.alpha(Theme.fg, Tokens.glyphAlpha)
        font.family: symbol ? Tokens.fontText : Tokens.fontGlyph
        font.pixelSize: symbol ? Tokens.display : Tokens.glyph
        font.weight: Tokens.weight
        renderType: Text.NativeRendering
    }
}
