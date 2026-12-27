pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: tile

    required property string name
    property var screen: null
    property var face: null
    property bool hot: false
    property bool sending: false
    property real progress: 0
    property bool finished: false
    readonly property bool landed: ring.landed

    readonly property real side: 150
    readonly property real pictureTop: 12
    readonly property real pictureWidth: 130
    readonly property real pictureHeight: 86
    readonly property real labelGap: 10
    readonly property real labelWidth: 136
    readonly property int labelLines: 2
    readonly property real hotScale: 1.07
    readonly property real hotRise: 4
    readonly property real ringSide: 33
    readonly property real ringLine: 3

    implicitWidth: side
    implicitHeight: side

    Spring {
        id: lifted
        feel: tile.hot ? Feels.enter : Feels.leave
        target: tile.hot && !Tokens.reducedMotion ? 1 : 0
    }
    Spring { id: named; feel: Feels.fade; target: tile.hot ? 1 : 0 }

    Item {
        id: body
        anchors.fill: parent
        transform: [
            Scale {
                origin.x: body.width / 2
                origin.y: body.height / 2
                xScale: 1 + (tile.hotScale - 1) * lifted.value
                yScale: xScale
            },
            Translate { y: -tile.hotRise * lifted.value }
        ]

        RoundedBox {
            anchors.fill: parent
            Concentric.minimum: Tokens.control
            color: Theme.alpha(Theme.fg, tile.hot ? Tokens.hoverBare : 0)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }

        Item {
            id: picture
            x: (tile.side - width) / 2
            y: tile.pictureTop
            width: tile.pictureWidth
            height: tile.pictureHeight

            DeviceOutline {
                anchors.fill: parent
                screen: tile.screen
                face: tile.face
            }
            ProgressRing {
                id: ring
                anchors.centerIn: parent
                width: tile.ringSide
                height: tile.ringSide
                line: tile.ringLine
                ticks: true
                progress: tile.sending ? tile.progress : -1
                finished: tile.finished
            }
        }

        Item {
            x: (tile.side - width) / 2
            y: picture.y + picture.height + tile.labelGap
            width: tile.labelWidth
            height: own.height

            Txt {
                id: own
                width: parent.width
                role: "name"
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                maximumLineCount: tile.labelLines
                elide: Text.ElideRight
                opacity: 1 - Tokens.unit(named.value)
                text: tile.name
            }
            Txt {
                width: parent.width
                role: "name"
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                maximumLineCount: tile.labelLines
                elide: Text.ElideRight
                opacity: Tokens.unit(named.value)
                visible: opacity > 0
                text: qsTr("Send to %1").arg(tile.name)
            }
        }
    }
}
