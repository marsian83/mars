pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: hero

    property real free: 0
    property real total: 0
    property real safe: 0
    property bool low: false
    property bool keyed: false
    property string line
    property string longestLine: line
    readonly property real keySize: 10
    readonly property real keyCorner: 3
    readonly property string freeWords: Format.driveSize(free)
    readonly property string totalWords: Format.driveSize(total)

    x: Tokens.pad
    width: parent ? parent.width - 2 * Tokens.pad : implicitWidth
    spacing: Tokens.gap
    bottomPadding: Tokens.pad

    Item {
        width: parent.width
        height: freeText.implicitHeight
        Txt {
            id: freeText
            role: "display"
            num: true
            text: hero.freeWords
        }
        Txt {
            anchors.baseline: freeText.baseline
            x: freeText.implicitWidth + Tokens.controlGap
            role: "sub"
            text: "free"
        }
        Txt {
            anchors.baseline: freeText.baseline
            anchors.right: parent.right
            role: "sub"
            num: true
            text: `of ${hero.totalWords}`
        }
    }
    SpaceBar {
        id: bar
        width: parent.width
        used: hero.total > 0 ? 1 - hero.free / hero.total : 0
        marked: hero.total > 0 ? hero.safe / hero.total : 0
        low: hero.low
        Accessible.role: Accessible.StaticText
        Accessible.name: `${hero.freeWords} free of ${hero.totalWords}`
    }
    Row {
        width: parent.width
        spacing: Tokens.controlGap
        RoundedBox {
            visible: hero.keyed
            y: (words.firstLineHeight - height) / 2
            width: hero.keySize
            height: hero.keySize
            radius: hero.keyCorner
            color: bar.markColor
        }
        Txt {
            id: words
            readonly property real firstLineHeight: implicitHeight / Math.max(1, lineCount)
            width: parent.width - (hero.keyed ? hero.keySize + parent.spacing : 0)
            height: Math.max(implicitHeight, longest.implicitHeight)
            role: "sub"
            num: true
            wrapMode: Text.Wrap
            text: hero.line
            Txt {
                id: longest
                visible: false
                width: words.width
                role: words.role
                num: true
                wrapMode: Text.Wrap
                text: hero.longestLine
            }
        }
    }
}
