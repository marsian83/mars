pragma ComponentBehavior: Bound
import QtQuick

DockLiftSurface {
    id: lift

    required property DockDrag drag
    required property real dockTop
    readonly property bool settled: !across.running && !along.running && !fade.running && copy.still
    readonly property alias left: copy.x
    readonly property alias top: copy.y
    readonly property alias seen: fade.value
    readonly property alias told: tell.value

    shown: drag.active

    function follow(): void {
        across.jump(drag.origin.x + drag.travel.x)
        along.jump(drag.origin.y + drag.travel.y)
        fade.jump(1)
    }

    function aim(): void {
        if (drag.vanishing) {
            fade.target = 0
        } else {
            across.target = drag.landingAt.x
            along.target = drag.landingAt.y
        }
    }

    function land(): void {
        aim()
        finishIfSettled()
    }

    function finishIfSettled(): void {
        if (drag.landing && settled)
            drag.end()
    }

    onFirstFrame: drag.copyDrawn = true
    onSettledChanged: finishIfSettled()

    Connections {
        target: lift.drag

        function onHeldChanged(): void {
            if (lift.drag.held)
                lift.follow()
        }

        function onTravelChanged(): void {
            if (lift.drag.held)
                lift.follow()
        }

        function onLandingChanged(): void {
            if (lift.drag.landing)
                lift.land()
        }

        function onLandingAtChanged(): void {
            if (lift.drag.landing)
                lift.aim()
        }
    }

    Spring {
        id: across
        feel: Feels.arrive
    }
    Spring {
        id: along
        feel: Feels.arrive
    }
    Spring {
        id: fade
        feel: Feels.fade
    }
    Spring {
        id: tell
        feel: Feels.fade
        target: lift.drag.placing && !lift.drag.vanishing ? 1 : 0
    }

    DockCopy {
        id: copy
        x: across.value
        y: lift.dockTop + along.value
        opacity: fade.value
        drag: lift.drag
        told: tell.value
        bounds: Qt.size(lift.width, lift.height)
    }
}
