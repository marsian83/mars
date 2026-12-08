pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: stage

    required property Overview overview
    required property LiveCapture capture
    required property real zoom
    required property real grip
    required property point offset
    required property var wallpaper
    readonly property var model: overview.model
    readonly property var spaces: model ? model.workspaces : []
    readonly property size monitor: model ? Qt.size(model.width, model.height) : Qt.size(1, 1)
    readonly property var rects: grid.rects
    readonly property int columns: grid.columns
    readonly property int zoomIndex: spaces.findIndex(w => w.num === overview.zoomWs)
    readonly property rect target: zoomIndex >= 0 && zoomIndex < rects.length ? rects[zoomIndex] : Qt.rect(0, 0, width, height)
    readonly property real lens: PinchMath.lens(target, Qt.size(width, height), zoom)
    readonly property point shift: PinchMath.shift(target, Qt.size(width, height), zoom, grip)
    readonly property var activeSpace: spaces.find(s => s.num === model?.active) ?? null
    readonly property bool shotShown: !overview.composed && capture.framed.includes("screen")
    readonly property bool activeLive: (activeSpace?.windows ?? []).every(w => capture.framed.includes(w.stable_id))
    readonly property bool activeCovered: shotShown && !activeLive
    readonly property bool activeClear: overview.shown && !activeCovered
    property real depthZoom: 0
    property real depthShare: 0
    readonly property real activeSteppedBack: depthZoom * depthShare
    readonly property real handedBack: overview.zoomWs === model?.active ? activeSteppedBack : depthZoom
    property var press: null
    property var drag: null
    property point pointer

    function placed(r: rect): rect {
        return Qt.rect(r.x * lens + shift.x + offset.x, r.y * lens + shift.y + offset.y, r.width * lens, r.height * lens)
    }

    function windowRect(card: rect, w: var): rect {
        const f = card.width / monitor.width
        return Qt.rect(card.x + w.x * f, card.y + w.y * f, w.w * f, w.h * f)
    }

    function within(x: real, y: real, r: rect): bool {
        return r.x <= x && x <= r.x + r.width && r.y <= y && y <= r.y + r.height
    }

    function hit(x: real, y: real): var {
        for (let i = 0; i < spaces.length && i < rects.length; ++i) {
            const card = rects[i]
            const label = Qt.rect(card.x, card.y + card.height, card.width, PinchMath.label)
            if (!within(x, y, card) && !within(x, y, label))
                continue
            let found = null
            for (const w of spaces[i].windows)
                if (within(x, y, windowRect(card, w)))
                    found = w
            return { num: spaces[i].num, window: found, card: card }
        }
        return null
    }

    onActiveClearChanged: if (!activeClear) activeStepBackShare.jump(0)

    function forget(): void {
        press = null
        drag = null
    }

    Binding {
        target: stage
        property: "depthZoom"
        value: stage.zoom
        when: !stage.overview.closing
        restoreMode: Binding.RestoreNone
    }
    Binding {
        target: stage
        property: "depthShare"
        value: activeStepBackShare.value
        when: !stage.overview.closing
        restoreMode: Binding.RestoreNone
    }

    Spring {
        id: activeStepBackShare
        feel: Feels.glide
        target: stage.activeClear ? 1 : 0
    }

    OutputPixels {
        id: screenPixels
        output: stage.model?.monitor ?? ""
    }

    CardGrid {
        id: grid
        count: stage.spaces.length
        width: stage.width
        height: stage.height
        aspect: stage.monitor.width / stage.monitor.height
    }

    LivePicture {
        id: screen
        width: stage.width
        height: stage.height
        capture: stage.capture
        key: "screen"
    }
    ScreenBlur {
        anchors.fill: parent
        source: screen
        shown: stage.capture.framed.includes("screen")
    }

    Repeater {
        model: stage.spaces
        WorkspaceCard {
            required property var modelData
            required property int index
            capture: stage.capture
            workspace: modelData
            place: index < stage.rects.length ? stage.placed(stage.rects[index]) : Qt.rect(0, 0, 0, 0)
            zoom: stage.zoom
            lens: stage.lens
            monitor: stage.monitor
            wallpaper: stage.wallpaper
            wallpaperPixels: screenPixels.size
            steppedBack: current ? stage.activeSteppedBack : stage.depthZoom
            barStrip: stage.model ? stage.model.reserved[1] : 0
            rounding: stage.model ? stage.model.rounding : 0
            current: stage.model !== null && modelData.num === stage.model.active
            shotShown: stage.shotShown
            covered: current && stage.activeCovered
            hoverWindow: stage.overview.hoverWindow
            dragged: stage.drag ? stage.drag.window.address : ""
            picked: (stage.overview.hover === modelData.num && (!stage.drag || stage.drag.from !== modelData.num))
                    || stage.overview.selected === modelData.num
            z: modelData.num === stage.overview.zoomWs ? 1 : 0
        }
    }

    LiftedPicture {
        visible: stage.drag !== null
        z: 2
        capture: stage.capture
        key: stage.drag ? stage.drag.window.stable_id : ""
        x: stage.drag ? stage.pointer.x - stage.drag.grab.x : 0
        y: stage.drag ? stage.pointer.y - stage.drag.grab.y : 0
        width: stage.drag ? stage.drag.size.width : 0
        height: stage.drag ? stage.drag.size.height : 0
        radius: stage.drag && stage.model ? stage.model.rounding * width / stage.drag.window.w : 0
    }

    OverviewPointer {
        anchors.fill: parent
        z: 3
        scene: stage
        overview: stage.overview
    }

    FramePulse {
        z: 4
        x: stage.width - 1
        y: stage.height - 1
        beat: stage.capture.beat
    }
}
