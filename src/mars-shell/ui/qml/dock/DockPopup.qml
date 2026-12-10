pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: popup

    required property var app
    required property real centre
    property var drawnApp: null
    property var watched: []
    readonly property string drawnId: drawnApp ? drawnApp.id : ""
    readonly property bool nameOnly: drawnApp !== null && drawnApp.windows.length === 0
    readonly property real dockRoom: Tokens.dockSlab + Tokens.dockEdge
    readonly property real heldCentre: Math.max(Tokens.dockEdge + presence.width / 2,
                                                Math.min(centre, width - Tokens.dockEdge - presence.width / 2))
    signal picked(string address)
    signal closeAsked(string address)
    signal minimizeAsked(string address)
    signal hovered(bool on)

    name: "dock-popup"
    hangs: false
    floating: true
    keyboard: LayerSurface.KeyboardNone
    anchors: LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
    implicitHeight: Tokens.dockRoomAbove + dockRoom
    corner: Qt.point(0.5, 1)
    holdX: 0.5

    onHeldCentreChanged: if (isOpen) glide.target = heldCentre

    function takePointer(): void {
        setInputItems([nameOnly ? untouchable : presence.body])
    }

    function shownIndexOf(address: string): int {
        for (let i = 0; i < shown.count; ++i)
            if (shown.get(i).address === address)
                return i
        return -1
    }

    function keep(windows: var): void {
        const wanted = windows.map(window => window.address)
        for (let i = shown.count - 1; i >= 0; --i)
            if (!wanted.includes(shown.get(i).address))
                shown.remove(i)
        windows.forEach((window, at) => {
            const found = popup.shownIndexOf(window.address)
            if (found < 0) {
                shown.insert(at, window)
            } else {
                if (found !== at)
                    shown.move(found, at, 1)
                shown.set(at, window)
            }
        })
        row.forceLayout()
    }

    function dropHiddenWindows(): void {
        const showing = drawnApp.windows.map(window => window.stable_id)
        const hidden = watched.filter(id => !showing.includes(id))
        if (hidden.length === 0)
            return
        liveCapture.unwatch(hidden)
        watched = watched.filter(id => showing.includes(id))
    }

    function watchWindows(): void {
        dropHiddenWindows()
        const fresh = drawnApp.windows.filter(window => !window.minimized && window.stable_id !== ""
                                                        && !watched.includes(window.stable_id))
                                      .map(window => window.stable_id)
        if (fresh.length === 0)
            return
        if (!liveCapture.running)
            liveCapture.start("")
        watched = watched.concat(fresh)
        liveCapture.watch(fresh, Tokens.dockLiveFps)
    }

    function stopPictures(): void {
        liveCapture.stop()
        watched = []
    }

    function forget(): void {
        stopPictures()
        drawnApp = null
        shown.clear()
    }

    onAppChanged: {
        if (!app) {
            close()
            return
        }
        drawnApp = app
        keep(app.windows)
        if (nameOnly)
            stopPictures()
        else
            watchWindows()
        if (isOpen)
            return
        glide.jump(heldCentre)
        open([])
    }
    onGone: if (!app) forget()
    onNameOnlyChanged: takePointer()
    Component.onCompleted: takePointer()

    Binding { target: popup.presence; property: "x"; value: Math.round(glide.value - popup.presence.width / 2) }
    Binding { target: popup.presence; property: "y"; value: popup.height - popup.dockRoom - Tokens.gap - popup.presence.height }
    Binding { target: popup.presence; property: "lift"; value: Tokens.dockPopupRise }
    Binding { target: popup.presence; property: "shrink"; value: 1 }

    HoverHandler {
        onHoveredChanged: popup.hovered(hovered)
    }

    LiveCapture {
        id: liveCapture
        tickRate: Tokens.dockLiveFps
    }

    Spring {
        id: glide
        feel: Feels.glide
    }

    ListModel { id: shown }

    Glass {
        inset: popup.nameOnly ? Tokens.dockNamePad : Tokens.dockPopupPad

        Item {
            id: untouchable
            visible: false
        }
        Txt {
            visible: popup.nameOnly
            leftPadding: Tokens.dockNamePad
            rightPadding: Tokens.dockNamePad
            size: Tokens.secondary
            text: popup.nameOnly ? popup.drawnApp.name : ""
        }

        Row {
            id: row
            spacing: Tokens.gap

            Repeater {
                model: shown

                DockPicture {
                    required property var model
                    capture: liveCapture
                    window: model
                    icon: popup.drawnApp?.icon ?? ""
                    onPicked: popup.picked(model.address)
                    onClosing: popup.closeAsked(model.address)
                    onMinimizing: popup.minimizeAsked(model.address)
                }
            }
        }
    }

    FramePulse {
        visible: liveCapture.running
        beat: liveCapture.beat
    }
}
