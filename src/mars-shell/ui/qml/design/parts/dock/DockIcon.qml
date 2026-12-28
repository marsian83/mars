pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: dockIcon

    required property string icon
    required property var windows
    property bool pressed: false
    property bool pointed: false
    property bool removing: false
    property int slotsFromPointed: 0
    property string flashing: ""
    readonly property bool otherPointed: slotsFromPointed !== 0
    readonly property bool still: !sink.running && !swell.running && !pull.running && !shade.running

    implicitWidth: Tokens.dockIcon
    implicitHeight: Tokens.dockIcon

    function flash(address: string): void {
        if (flashing === "")
            flashing = address
    }

    function endFlash(): void {
        flashing = ""
    }

    function pullToPointed(): real {
        if (!otherPointed || Tokens.reducedMotion)
            return 0
        const distance = Math.min(Math.abs(slotsFromPointed), Tokens.dockPullPx.length - 1)
        return -Math.sign(slotsFromPointed) * Tokens.dockPullPx[distance]
    }

    onPressedChanged: {
        sink.feel = pressed ? Feels.press : Feels.snap
        sink.target = pressed ? Feels.pressScale : 1
    }

    Spring { id: sink; feel: Feels.press; target: 1 }
    Spring {
        id: swell
        feel: Feels.fit
        target: dockIcon.pointed && !Tokens.reducedMotion ? Tokens.dockPointedScale : 1
    }
    Spring {
        id: pull
        feel: Feels.fit
        target: dockIcon.pullToPointed()
    }
    Spring {
        id: shade
        essential: true
        feel: Feels.glide
        target: dockIcon.removing ? Tokens.dockRemovingAlpha : dockIcon.otherPointed ? Tokens.dockUnpointedAlpha : 1
    }

    Item {
        width: dockIcon.width
        height: dockIcon.height
        opacity: shade.value
        transform: [
            Scale {
                origin.x: dockIcon.width / 2
                origin.y: dockIcon.height
                xScale: sink.value * swell.value
                yScale: sink.value * swell.value
            },
            Scale {
                origin.x: dockIcon.width / 2
                origin.y: dockIcon.height / 2
                xScale: (light.item as DockFlash)?.swell ?? 1
                yScale: xScale
            },
            Translate { x: pull.value }
        ]

        AppIcon {
            anchors.fill: parent
            size: Tokens.dockIcon
            names: dockIcon.icon !== "" ? [dockIcon.icon] : null
        }
        Loader {
            id: light
            anchors.fill: parent
            active: dockIcon.flashing !== ""
            sourceComponent: DockFlash {
                onOver: Qt.callLater(dockIcon.endFlash)
            }
        }
    }

    DockMarks {
        anchors.horizontalCenter: parent.horizontalCenter
        y: dockIcon.height + Tokens.dockMarkBelow
        windows: dockIcon.windows
        lit: dockIcon.flashing
        landed: (light.item as DockFlash)?.landed ?? 0
    }
}
