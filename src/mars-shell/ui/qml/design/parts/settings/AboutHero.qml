pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hero

    property string name
    property string version
    property string updated
    property Component trail: null
    readonly property int markSize: 64
    readonly property int lineGap: 4

    width: parent ? parent.width : implicitWidth
    implicitHeight: words.implicitHeight + Tokens.groupGap
    height: implicitHeight

    Column {
        id: words
        anchors.horizontalCenter: parent.horizontalCenter
        y: Tokens.groupGap
        spacing: hero.lineGap
        Glyph {
            anchors.horizontalCenter: parent.horizontalCenter
            tone: "accent"
            font.pixelSize: hero.markSize
            text: Tokens.glyphBarLogo
        }
        Txt {
            anchors.horizontalCenter: parent.horizontalCenter
            role: "display"
            text: hero.name
        }
        Txt {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: text !== ""
            role: "meta"
            num: true
            text: hero.version
        }
        Txt {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: text !== ""
            role: "meta"
            text: hero.updated
        }
    }
    Loader {
        anchors.right: parent.right
        anchors.rightMargin: Tokens.heroEnd
        y: Tokens.groupGap
        sourceComponent: hero.trail
        active: hero.trail !== null
    }
}
