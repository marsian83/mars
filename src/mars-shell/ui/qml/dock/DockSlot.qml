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
    readonly property bool isPointed: index === pointedAt
    property var drawnApp: ({ id: appId, name: "", icon: "", pinned: false, windows: [] })
    readonly property bool resting: revealed || (!open && share === 0)
    readonly property alias icon: face
    signal activated(DockIcon icon)
    signal asked(Item icon)
    signal pointed(bool on)
    signal gone()
    signal rested()

    open: !arriving
    slideRight: false
    clips: false
    z: isPointed ? 1 : 0

    onAppChanged: if (app) drawnApp = app
    onLeavingChanged: if (leaving) open = false
    onShareChanged: if (leaving && share === 0) gone()
    onRestingChanged: if (resting) rested()
    Component.onCompleted: {
        if (app)
            drawnApp = app
        if (arriving)
            open = true
    }

    Item {
        width: Tokens.dockIcon + Tokens.gap
        height: Tokens.dockIcon
        enabled: !slot.leaving

        DockIcon {
            id: face
            x: Tokens.gap / 2
            opacity: slot.share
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
            onTapped: slot.activated(face)
        }
        SecondaryTap {
            onAsked: slot.asked(face)
        }
    }
}
