pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: texts

    required property string title
    required property color titleColor
    required property bool titleStrong
    required property int titleLines
    required property int titleElide
    required property Component titleTrail
    required property string face
    required property string sub
    required property Component subLead
    required property string subDot
    required property int subDotGap
    required property bool subNum
    required property string subTone
    readonly property real titleAdvance: titleMetrics.advanceWidth

    TextMetrics { id: titleMetrics; font: titleText.font; text: texts.title }
    Item {
        width: parent.width
        height: titleText.height
        Txt {
            id: titleText
            width: texts.titleTrail !== null ? Math.min(implicitWidth, parent.width - titleTrailSlot.width - Tokens.chatMarkGap) : parent.width
            text: texts.title
            elide: texts.titleLines > 1 ? Text.ElideRight : texts.titleElide
            wrapMode: texts.titleLines > 1 ? Text.Wrap : Text.NoWrap
            maximumLineCount: texts.titleLines
            color: texts.titleColor
            role: texts.titleStrong ? "strong" : ""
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
            width: parent.width - x
            text: texts.sub
            elide: Text.ElideRight
            num: texts.subNum
            font.family: texts.face !== "" ? texts.face : Tokens.fontText
            lineHeightMode: texts.face !== "" ? Text.FixedHeight : Text.ProportionalHeight
            lineHeight: texts.face !== "" ? Math.round(font.pixelSize * Tokens.faceLineHeight) : 1
            height: texts.face !== "" ? lineCount * lineHeight : implicitHeight
            size: Tokens.secondary
            color: Tokens.tone(texts.subTone, Theme.alpha(Theme.fg, Tokens.secondaryAlpha))
        }
    }
}
