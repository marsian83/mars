pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: lockup

    property url icon
    property string glyph
    required property string name
    property string summary
    property string kicker
    property int iconSize: Tokens.storeRowIcon
    property string nameRole: "strong"
    property color ink: Theme.fg
    property bool summaryError: false
    property color errorInk: Tokens.tone("danger", ink)
    readonly property Item iconItem: picture
    readonly property Item nameItem: title
    readonly property Item summaryItem: line

    implicitHeight: Math.max(picture.height, words.implicitHeight)

    AppIcon {
        id: picture
        anchors.verticalCenter: parent.verticalCenter
        size: lockup.iconSize
        source: lockup.icon
        glyph: lockup.glyph
    }

    Column {
        id: words
        x: picture.width + Tokens.storeLockupGap
        width: Math.max(0, lockup.width - x)
        anchors.verticalCenter: parent.verticalCenter

        Txt {
            width: parent.width
            visible: lockup.kicker !== ""
            role: "caption"
            elide: Text.ElideRight
            color: Theme.alpha(lockup.ink, Tokens.secondaryAlpha)
            text: lockup.kicker
        }
        Txt {
            id: title
            width: parent.width
            role: lockup.nameRole
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: lockup.ink
            text: lockup.name
        }
        Txt {
            id: line
            width: parent.width
            visible: lockup.summary !== ""
            role: "sub"
            elide: Text.ElideRight
            color: lockup.summaryError ? lockup.errorInk : Theme.alpha(lockup.ink, Tokens.secondaryAlpha)
            text: lockup.summary
        }
    }
}
