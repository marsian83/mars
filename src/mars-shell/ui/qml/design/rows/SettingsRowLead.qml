pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: leadBox

    required property string lead
    required property string leadClass
    required property string leadTint
    required property string leadPicture
    required property url icon
    required property var iconNames
    required property Component leadControl
    required property bool emojiLead
    required property bool hasMark
    required property color mark
    required property string markShape
    required property int leadWidth
    required property int flagSize
    required property real leadGlyphAlpha
    required property real evenRowNudge

    Loader {
        anchors.centerIn: parent
        sourceComponent: leadBox.leadControl
        active: leadBox.leadControl !== null
    }
    AccountPicture {
        id: leadPictured
        anchors.centerIn: parent
        visible: leadBox.leadPicture !== ""
        size: leadBox.leadWidth
        picture: leadBox.leadPicture
    }
    Badge {
        anchors.centerIn: parent
        visible: leadBox.leadClass.indexOf("badge") >= 0 && leadPictured.status !== Image.Ready
        glyph: leadBox.lead
        tone: leadBox.leadClass.indexOf(" on") >= 0 ? "on" : leadBox.leadClass.indexOf("alert") >= 0 ? "danger" : leadBox.leadClass.indexOf("attention") >= 0 ? "attention" : ""
        tint: leadBox.leadTint
    }
    Glyph {
        anchors.centerIn: parent
        anchors.verticalCenterOffset: leadBox.evenRowNudge
        visible: leadBox.lead !== "" && leadPictured.status !== Image.Ready && leadBox.leadClass.indexOf("badge") < 0 && !leadBox.emojiLead && !leadIcon.visible
        text: leadBox.lead
        color: leadBox.leadClass === "flag" ? Theme.fg : Theme.alpha(Theme.fg, leadBox.leadGlyphAlpha)
        font.pixelSize: leadBox.leadClass === "flag" ? leadBox.flagSize : Tokens.glyph
    }
    Txt {
        anchors.centerIn: parent
        anchors.horizontalCenterOffset: leadBox.evenRowNudge
        visible: leadBox.emojiLead
        text: leadBox.lead
        font.family: Tokens.fontEmoji
        size: leadBox.flagSize * Tokens.emojiScale
    }
    AppIcon {
        id: leadIcon
        anchors.centerIn: parent
        visible: !!leadBox.iconNames && leadBox.iconNames.length > 0 && leadBox.icon.toString() === ""
        names: leadBox.iconNames
        glyph: leadBox.lead
        size: Tokens.leadIcon
    }
    RoundedBox {
        visible: leadBox.hasMark
        readonly property bool dot: leadBox.markShape === "dot"
        readonly property int dotSize: 10
        readonly property int barWidth: 4
        readonly property int barHeight: 28
        x: dot ? 9 : 12
        anchors.verticalCenter: parent.verticalCenter
        width: dot ? dotSize : barWidth
        height: dot ? dotSize : barHeight
        radius: width / 2
        color: leadBox.mark
    }
    Image {
        anchors.centerIn: parent
        visible: leadBox.icon.toString() !== ""
        source: leadBox.icon
        sourceSize: Qt.size(Tokens.leadIcon, Tokens.leadIcon)
    }
}
