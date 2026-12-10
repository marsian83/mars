pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: carried

    property bool wanted: false
    property var files: []
    property int count: files.length
    property url url: ""
    property bool bare: false
    property bool shooting: false
    readonly property bool ready: url.toString() !== "" || bare
    readonly property point hotSpot: Qt.point(width / 2, height + raise)
    readonly property var stacked: files.slice(0, fan.length)
    readonly property string noun: files.every(file => file.kind === "folder") ? "folder"
                                 : files.some(file => file.kind === "folder") ? "item" : "file"
    readonly property real raise: 6
    readonly property int side: 64
    readonly property int room: 24
    readonly property int gap: 6
    readonly property real corner: Tokens.small
    readonly property real seeThrough: 0.7
    readonly property var fan: [[0, 0, 0, 0], [9, -2, 7, 0.1], [-8, 3, -8, 0.18]]
    readonly property var shadow: [[6, 12, 0.22], [1, 2, 0.4]]
    readonly property var shadowRoom: [12, 8, 18]
    readonly property int nameMost: 150
    readonly property int pillPadX: 8
    readonly property int pillPadY: 2
    readonly property int badgeHeight: 20
    readonly property int badgePadX: 6
    readonly property int badgeRing: 2
    readonly property int badgeOutX: 10
    readonly property int badgeOutY: 8
    readonly property int waitMs: 150
    readonly property real offStage: -100000

    x: offStage
    width: drawn.item?.width ?? 0
    height: drawn.item?.height ?? 0

    function take(): void {
        if (!drawn.item || ready || shooting)
            return
        shooting = true
        const asked = drawn.item.grabToImage(result => {
            carried.shooting = false
            if (carried.wanted)
                carried.url = result.url
        })
        if (!asked)
            bare = true
    }

    onWantedChanged: {
        if (wanted)
            return
        wait.stop()
        url = ""
        bare = false
        shooting = false
    }

    Timer { id: wait; interval: carried.waitMs; onTriggered: carried.take() }

    component Card: Item {
        id: card

        required property var file
        required property var place
        readonly property bool settled: !picture.expected || picture.shown

        x: place[0]
        y: place[1]
        width: carried.side
        height: carried.side
        rotation: place[2]
        antialiasing: true

        Shadow {
            visible: picture.shown
            radius: carried.corner
            layers: carried.shadow
            room: carried.shadowRoom
        }
        RoundedLayer {
            anchors.fill: parent
            radius: carried.corner
            color: "transparent"
            FilePicture {
                id: picture
                anchors.fill: parent
                file: card.file
                size: carried.side
            }
            Rectangle {
                anchors.fill: parent
                visible: picture.shown && card.place[3] > 0
                color: Qt.rgba(0, 0, 0, card.place[3])
            }
        }
        RoundedBox {
            anchors.fill: parent
            visible: picture.shown
            radius: carried.corner
            color: "transparent"
            antialiasing: true
            border.width: 1
            border.color: Theme.alpha(Theme.fg, Tokens.hairlineAlpha)
        }
    }

    Loader {
        id: drawn
        active: carried.wanted && carried.files.length > 0
        onLoaded: wait.restart()
        sourceComponent: Item {
            id: whole

            property int settledCards: 0
            readonly property bool settled: settledCards === carried.stacked.length
            onSettledChanged: if (settled) carried.take()
            Component.onCompleted: Qt.callLater(() => {
                if (whole.settled)
                    carried.take()
            })

            width: Math.max(pill.width, carried.side + 2 * carried.room)
            height: pill.y + pill.height

            Item {
                id: stack
                x: (whole.width - width) / 2
                y: carried.room
                width: carried.side
                height: carried.side
                opacity: carried.seeThrough
                layer.enabled: true
                PixelSnap.active: true

                Repeater {
                    model: carried.stacked.length
                    delegate: Card {
                        required property int index
                        readonly property int depth: carried.stacked.length - 1 - index
                        file: carried.stacked[depth]
                        place: carried.fan[depth]
                        onSettledChanged: whole.settledCards += settled ? 1 : -1
                        Component.onCompleted: if (settled) whole.settledCards += 1
                    }
                }
            }
            RoundedBox {
                visible: carried.count > 1
                x: stack.x + stack.width + carried.badgeOutX - width
                y: stack.y - carried.badgeOutY
                width: Math.max(height, number.implicitWidth + 2 * (carried.badgePadX + carried.badgeRing))
                height: carried.badgeHeight + 2 * carried.badgeRing
                radius: height / 2
                color: Theme.accent
                border.width: carried.badgeRing
                border.color: Theme.alpha(Theme.bg, Tokens.glassAlpha)
                Txt {
                    id: number
                    anchors.centerIn: parent
                    size: Tokens.caption
                    font.weight: Font.Bold
                    num: true
                    color: Theme.bg
                    text: Format.count(carried.count, carried.noun, carried.noun + "s")
                }
            }
            RoundedBox {
                id: pill
                x: (whole.width - width) / 2
                y: stack.y + stack.height + carried.gap
                width: name.width + 2 * carried.pillPadX
                height: name.implicitHeight + 2 * carried.pillPadY
                radius: height / 2
                color: Theme.alpha(Theme.bg, Tokens.glassAlpha)
                Txt {
                    id: name
                    anchors.centerIn: parent
                    width: Math.min(implicitWidth, carried.nameMost)
                    size: Tokens.secondary
                    font.weight: Font.Medium
                    text: carried.files[0]?.name ?? ""
                    elide: Text.ElideMiddle
                }
            }
        }
    }
}
