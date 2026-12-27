pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: texts

    required property string title
    required property color titleColor
    required property string titleRole
    required property int titleLines
    required property int titleElide
    required property Component titleTrail
    required property string face
    required property string sub
    required property Component subLead
    required property Component subTrail
    required property string subDot
    required property int subDotGap
    required property bool subNum
    required property int subLines
    required property string subTone
    readonly property real titleAdvance: titleMetrics.advanceWidth
    readonly property string cutText: [titleText.truncated ? title : "", subText.truncated ? sub : ""].filter(line => line !== "").join("\n")

    TextMetrics { id: titleMetrics; font: titleText.font; text: texts.title }
    Item {
        width: parent.width
        height: titleText.height
        Txt {
            id: titleText
            width: texts.titleTrail !== null ? Math.min(implicitWidth, parent.width - titleTrailSlot.width - Tokens.chatMarkGap) : parent.width
            horizontalAlignment: Text.AlignLeft
            text: texts.title
            elide: texts.titleLines > 1 ? Text.ElideRight : texts.titleElide
            wrapMode: texts.titleLines > 1 ? Text.Wrap : Text.NoWrap
            maximumLineCount: texts.titleLines
            color: texts.titleColor
            role: texts.titleRole
            font.family: texts.face !== "" ? texts.face : Tokens.fontText
            lineHeightMode: texts.face !== "" ? Text.FixedHeight : Text.ProportionalHeight
            lineHeight: texts.face !== "" ? Math.round(font.pixelSize * Tokens.faceLineHeight) : 1
            height: texts.face !== "" ? lineCount * lineHeight : implicitHeight
        }
        Loader {
            id: titleTrailSlot
            x: titleText.width + Tokens.chatMarkGap
            anchors.verticalCenter: titleText.verticalCenter
            sourceComponent: texts.titleTrail
            active: texts.titleTrail !== null
        }
    }
    Row {
        width: parent.width
        visible: texts.sub !== ""
        Loader {
            sourceComponent: texts.subLead
            active: texts.subLead !== null
            anchors.verticalCenter: parent.verticalCenter
        }
        Item {
            visible: texts.subDot !== ""
            width: subDotMark.width + texts.subDotGap
            height: subDotMark.height
            anchors.verticalCenter: parent.verticalCenter
            StateDot { id: subDotMark; tone: texts.subDot }
        }
        Txt {
            id: subText
            width: subTrailRoom.visible ? Math.min(implicitWidth, parent.width - x - subTrailRoom.width) : parent.width - x
            horizontalAlignment: Text.AlignLeft
            text: texts.sub
            elide: Text.ElideRight
            maximumLineCount: texts.subLines
            wrapMode: texts.subLines > 1 ? Text.Wrap : Text.NoWrap
            num: texts.subNum
            font.family: texts.face !== "" ? texts.face : Tokens.fontText
            lineHeightMode: texts.face !== "" ? Text.FixedHeight : Text.ProportionalHeight
            lineHeight: texts.face !== "" ? Math.round(font.pixelSize * Tokens.faceLineHeight) : 1
            height: texts.face !== "" ? lineCount * lineHeight : implicitHeight
            size: Tokens.secondary
            color: Tokens.tone(texts.subTone, Theme.alpha(Theme.fg, Tokens.secondaryAlpha))
        }
        Item {
            id: subTrailRoom
            visible: texts.subTrail !== null
            width: subTrailSlot.width + Tokens.gap
            height: subText.height
            Loader {
                id: subTrailSlot
                x: Tokens.gap
                anchors.verticalCenter: parent.verticalCenter
                sourceComponent: texts.subTrail
                active: texts.subTrail !== null
            }
        }
    }
}
