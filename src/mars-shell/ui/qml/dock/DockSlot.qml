pragma ComponentBehavior: Bound
import QtQuick

Reveal {
    id: slot

    required property string appId
    required property bool leaving
    required property bool arriving
    required property var app
    required property int index
    required property int pointedAt
    required property DockDrag drag
    property real shift: 0
    property bool liftCancelled: false
    readonly property bool isPointed: index === pointedAt
    readonly property bool carried: drag.appId === appId
    readonly property bool hidden: carried && drag.copyDrawn && !drag.placing
    readonly property real drawnX: x + slide.value
    property var drawnApp: ({ id: appId, name: "", icon: "", pinned: false, windows: [] })
    readonly property bool resting: (revealed || (!open && share === 0)) && !slide.running
    readonly property alias icon: face
    signal activated()
    signal asked(Item icon)
    signal pointed(bool on)
    signal gone()
    signal rested()
    signal liftStarted()
    signal liftMoved(real dx, real dy)
    signal liftOver(bool dropped)

    open: !arriving
    slideRight: false
    clips: false
    z: isPointed || face.flashing !== "" ? 1 : 0
    transform: Translate { x: slide.value }

    function keepAt(drawn: real): void {
        if (drawn !== drawnX)
            slide.value = drawn - x
    }

    function finishLift(): void {
        liftOver(!liftCancelled)
    }

    onAppChanged: {
        if (app)
            drawnApp = app
    }
    onHiddenChanged: {
        const wanted = hidden ? 0 : 1
        if (drag.leftDock && carried)
            presence.target = wanted
        else
            presence.jump(wanted)
    }
    onLeavingChanged: if (leaving) open = false
    onShareChanged: if (leaving && share === 0) gone()
    onRestingChanged: if (resting) rested()
    Component.onCompleted: {
        if (app)
            drawnApp = app
        if (arriving)
            open = true
    }

    Spring {
        id: slide
        feel: Feels.glide
        target: slot.shift
    }

    Spring {
        id: presence
        feel: Feels.fade
        value: 1
        target: 1
    }

    Item {
        width: Tokens.dockIcon + Tokens.gap
        height: Tokens.dockIcon
        enabled: !slot.leaving

        DockIcon {
            id: face
            x: Tokens.gap / 2
            visible: opacity > 0
            opacity: slot.share * presence.value
            icon: slot.drawnApp.icon ?? ""
            windows: slot.drawnApp.windows
            pressed: tap.pressed
            pointed: slot.isPointed
            slotsFromPointed: slot.pointedAt < 0 ? 0 : slot.index - slot.pointedAt
        }

        HoverHandler {
            onHoveredChanged: slot.pointed(hovered)
        }
        TapHandler {
            id: tap
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: slot.activated()
        }
        DragHandler {
            target: null
            enabled: slot.revealed && !slot.leaving
            onActiveChanged: {
                if (active) {
                    slot.liftCancelled = false
                    slot.liftStarted()
                } else {
                    Qt.callLater(slot.finishLift)
                }
            }
            onCentroidChanged: {
                if (active)
                    slot.liftMoved(centroid.scenePosition.x - centroid.scenePressPosition.x,
                                   centroid.scenePosition.y - centroid.scenePressPosition.y)
            }
            onGrabChanged: transition => {
                if (transition === PointerDevice.CancelGrabExclusive)
                    slot.liftCancelled = true
            }
        }
        SecondaryTap {
            onAsked: slot.asked(face)
        }
    }
}
