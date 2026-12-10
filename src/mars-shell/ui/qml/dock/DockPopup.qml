pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: popup

    required property var app
    required property real centre
    required property real roomWidth
    property var drawnApp: null
    property string watched: ""
    property bool up: false
    readonly property string drawnId: drawnApp ? drawnApp.id : ""
    readonly property Item body: presence.body
    signal picked(string address)
    signal closing(string address)
    signal hovered(bool on)

    visible: drawnApp !== null
    width: card.implicitWidth
    height: card.implicitHeight
    x: Math.max(Tokens.dockEdge, Math.min(centre - width / 2, roomWidth - width - Tokens.dockEdge))

    function watchWindows(): void {
        const ids = drawnApp.windows.map(window => window.stable_id).filter(id => id !== "")
        const key = ids.join(" ")
        if (key === watched)
            return
        watched = key
        liveCapture.start("")
        liveCapture.watch(ids, Tokens.dockLiveFps)
    }

    function forget(): void {
        liveCapture.stop()
        watched = ""
        drawnApp = null
    }

    onAppChanged: {
        if (!app) {
            up = false
            presence.leave(() => { if (!popup.app) popup.forget() })
            return
        }
        drawnApp = app
        watchWindows()
        if (up)
            return
        up = true
        presence.enter()
    }

    HoverHandler {
        onHoveredChanged: popup.hovered(hovered)
    }

    LiveCapture {
        id: liveCapture
        tickRate: Tokens.dockLiveFps
    }

    Presence {
        id: presence
        width: popup.width
        height: popup.height
        origin: Qt.point(0.5, 1)
        lift: Tokens.dockPopupRise
        shrink: 1

        Glass {
            id: card
            inset: Tokens.dockPopupPad

            Row {
                spacing: Tokens.gap

                Repeater {
                    model: popup.drawnApp ? popup.drawnApp.windows : []

                    DockPicture {
                        required property var modelData
                        capture: liveCapture
                        window: modelData
                        icon: popup.drawnApp?.icon ?? ""
                        onPicked: popup.picked(modelData.address)
                        onClosing: popup.closing(modelData.address)
                    }
                }
            }
        }
    }

    FramePulse {
        visible: liveCapture.running
        beat: liveCapture.beat
    }
}
