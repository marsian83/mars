pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: shelf

    property var devices: []
    property real iconLeft: 0
    property real iconWidth: 0
    property bool iconAtEnd: true
    property string sendingKey: ""
    property real progress: 0
    property bool finished: false
    property point pointer: Qt.point(0, 0)
    property bool pointed: false
    property string phase: "gone"
    property string overKey: ""
    readonly property bool holdsDrag: overKey !== ""
    readonly property alias shape: card
    property real leftOpen: 1
    readonly property bool live: phase === "hold" || phase === "after"
    signal chosen(string key, DragEvent drop)
    signal settled()
    signal gone()

    readonly property real tileSide: 150
    readonly property real tileGap: 6
    readonly property real seedHeight: 24
    readonly property real foldedScale: 0.5
    readonly property real overOpen: 1.2
    readonly property real hotFrom: 0.85
    readonly property real shownFrom: 0.02
    readonly property int holdMs: 2000
    readonly property real iconGrace: 28
    readonly property real stayPx: 40
    readonly property int sendingMs: 1500
    readonly property int sentMs: 700

    readonly property int count: devices.length
    readonly property real fullWidth: 2 * Tokens.pad + count * tileSide + (count - 1) * tileGap
    readonly property real fullHeight: 2 * Tokens.pad + tileSide
    readonly property real seedWidth: Math.max(seedHeight, iconWidth)
    readonly property real centreX: iconWidth > 0 ? iconLeft + iconWidth / 2 : iconAtEnd ? width - Tokens.gap - fullWidth / 2 : Tokens.gap + fullWidth / 2
    readonly property real cardTop: Tokens.barReach + Tokens.gap
    readonly property rect fullRect: Qt.rect(leftFor(fullWidth), cardTop, fullWidth, fullHeight)
    readonly property rect iconRect: Qt.rect(iconWidth > 0 ? iconLeft : centreX, Tokens.barTop, iconWidth, Tokens.barHeight)
    readonly property real opened: open.value
    readonly property real unfolded: Tokens.reducedMotion ? 1 : opened
    readonly property real openShare: Tokens.unit(unfolded)
    readonly property real cardWidth: seedWidth + (fullWidth - seedWidth) * unfolded
    readonly property real cardHeight: seedHeight + (fullHeight - seedHeight) * unfolded
    property bool summoned: false
    readonly property bool wanted: summoned || holdsDrag
    readonly property bool takesHot: live && opened > hotFrom && !presence.leaving

    function leftFor(cardSpan: real): real {
        return Math.max(Tokens.gap, Math.min(centreX - cardSpan / 2, width - Tokens.gap - cardSpan))
    }
    function smoothstep(from: real, to: real, at: real): real {
        const t = Tokens.unit((at - from) / (to - from))
        return t * t * (3 - 2 * t)
    }
    function distance(area: rect, at: point): real {
        const dx = Math.max(area.x - at.x, 0, at.x - area.x - area.width)
        const dy = Math.max(area.y - at.y, 0, at.y - area.y - area.height)
        return Math.hypot(dx, dy)
    }
    function follow(): void {
        if (!pointed) {
            summoned = false
            return
        }
        const nearIcon = distance(iconRect, pointer) <= iconGrace
        const onShelf = distance(fullRect, pointer) <= stayPx
        summoned = nearIcon || (summoned && onShelf)
    }
    function enter(): void {
        phase = "hold"
        summoned = false
        open.jump(1)
        presence.clearHome()
        presence.enter()
        hold.restart()
    }
    function send(key: string): void {
        hold.stop()
        phase = "sending"
        sendingKey = key
        sendingLimit.restart()
    }
    function leave(): void {
        hold.stop()
        sendingLimit.stop()
        sent.stop()
        leftOpen = open.value
        phase = "leaving"
        if (opened < 0.5)
            presence.setHome(0, 0)
        presence.leave(null)
    }

    onPointerChanged: follow()
    onPointedChanged: follow()

    Spring {
        id: open
        feel: Tokens.reducedMotion ? Feels.fade : open.target > open.value ? Feels.unfold : Feels.leave
        target: shelf.phase === "after" ? (shelf.wanted ? 1 : 0) : shelf.phase === "leaving" ? shelf.leftOpen : 1
    }
    Timer { id: hold; interval: shelf.holdMs; onTriggered: shelf.phase = "after" }
    Timer { id: sendingLimit; interval: shelf.sendingMs; onTriggered: if (!sent.running) shelf.settled() }
    Timer { id: sent; interval: shelf.sentMs; onTriggered: shelf.settled() }

    Presence {
        id: presence
        x: shelf.fullRect.x
        y: shelf.fullRect.y
        width: shelf.fullWidth
        height: shelf.fullHeight
        lift: Tokens.lift
        origin: Qt.point(Tokens.unit((shelf.centreX - shelf.fullRect.x) / Math.max(1, shelf.fullWidth)), 0)
        onGone: {
            shelf.phase = "gone"
            shelf.gone()
        }

        Glass {
            id: card
            x: shelf.leftFor(shelf.cardWidth) - shelf.fullRect.x
            width: shelf.cardWidth
            height: shelf.cardHeight
            visible: shelf.opened > shelf.shownFrom
            opacity: shelf.smoothstep(shelf.shownFrom, 0.3, shelf.opened)
            corner: shelf.seedHeight / 2 + (Tokens.card - shelf.seedHeight / 2) * shelf.openShare
            defaultCorner: shelf.seedHeight / 2 + (Tokens.defaultCard - shelf.seedHeight / 2) * shelf.openShare
            backdrop: Item {
                anchors.fill: parent
                clip: true

                Row {
                    readonly property real foldedX: shelf.centreX - shelf.leftFor(shelf.cardWidth) - shelf.fullWidth / 2
                    readonly property real openX: shelf.fullRect.x - shelf.leftFor(shelf.cardWidth)
                    x: foldedX + (openX - foldedX) * shelf.openShare
                    width: shelf.fullWidth
                    padding: Tokens.pad
                    spacing: shelf.tileGap
                    transformOrigin: Item.Top
                    scale: shelf.foldedScale + (1 - shelf.foldedScale) * Math.min(shelf.unfolded, shelf.overOpen)
                    opacity: shelf.smoothstep(0.4, 0.92, shelf.opened)
                    visible: opacity > 0

                    Repeater {
                        model: shelf.devices
                        Item {
                            id: slot
                            required property var modelData
                            readonly property bool sending: shelf.sendingKey === modelData.key
                            width: shelf.tileSide
                            height: shelf.tileSide

                            SendTile {
                                anchors.fill: parent
                                name: slot.modelData.name
                                screen: slot.modelData.screen ?? null
                                face: slot.modelData.face ?? null
                                hot: target.containsDrag && shelf.takesHot
                                sending: slot.sending
                                progress: slot.sending ? shelf.progress : 0
                                finished: slot.sending && shelf.finished
                                onLandedChanged: if (landed) sent.restart()
                            }
                            DropArea {
                                id: target
                                anchors.fill: parent
                                onEntered: shelf.overKey = slot.modelData.key
                                onExited: if (shelf.overKey === slot.modelData.key) shelf.overKey = ""
                                onDropped: drop => {
                                    if (shelf.live)
                                        shelf.chosen(slot.modelData.key, drop)
                                    else
                                        drop.accepted = false
                                    shelf.overKey = ""
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
