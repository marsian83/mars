pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: lift

    required property DockDrag drag
    required property real dockTop
    readonly property bool settled: !across.running && !along.running && !fade.running && face.still
    readonly property int riseFree: Tokens.dockRemoveRise + Tokens.dockIcon
    readonly property int riseCeiling: Tokens.chipHeight + 2 * Tokens.gap

    name: "dock-lift"
    layer: LayerSurface.Top
    anchors: LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    exclusiveZone: -1
    keyboard: LayerSurface.KeyboardNone
    inputTransparent: true
    shown: drag.active
    implicitHeight: Tokens.dockRoomAbove + Tokens.dockSlab + Tokens.dockEdge

    function heldAlong(): real {
        const raw = drag.origin.y + drag.travel.y
        const rise = drag.origin.y - raw
        if (rise <= riseFree)
            return raw
        const give = drag.origin.y - (riseCeiling - dockTop) - riseFree
        const extra = give * (rise - riseFree) / (give + rise - riseFree)
        return drag.origin.y - (riseFree + extra)
    }

    function follow(): void {
        across.jump(drag.origin.x + drag.travel.x)
        along.jump(heldAlong())
        fade.jump(1)
    }

    function aim(): void {
        if (drag.vanishing) {
            fade.target = 0
        } else if (Tokens.reducedMotion) {
            across.jump(drag.landingAt.x)
            along.jump(drag.landingAt.y)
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
        feel: Tokens.springy(Feels.arrive)
    }
    Spring {
        id: along
        feel: Tokens.springy(Feels.arrive)
    }
    Spring {
        id: fade
        feel: Feels.fade
    }
    Spring {
        id: tell
        feel: Feels.fade
        target: lift.drag.removing ? 1 : 0
    }

    Item {
        id: copy
        x: across.value
        y: lift.dockTop + along.value
        width: Tokens.dockIcon
        height: Tokens.dockIcon
        opacity: fade.value

        DockIcon {
            id: face
            anchors.fill: parent
            icon: lift.drag.app?.icon ?? ""
            windows: lift.drag.app?.windows ?? []
            pointed: lift.drag.held
            removing: lift.drag.removing || lift.drag.vanishing
        }
        StatusPill {
            anchors.horizontalCenter: parent.horizontalCenter
            y: -height - Tokens.gap
            text: "Remove"
            opacity: tell.value
            visible: opacity > 0
        }
    }
}
