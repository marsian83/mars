pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: drag

    property var app: null
    property bool held: false
    property bool placing: false
    property bool leftDock: false
    property bool landing: false
    property bool vanishing: false
    property bool copyDrawn: false
    property int begun: 0
    property int home: -1
    property int keptOthers: 0
    property int rawGap: 0
    property real room: 0
    property point origin
    property point travel
    property point landingAt
    readonly property string appId: app?.id ?? ""
    readonly property bool active: appId !== ""
    readonly property bool kept: app?.pinned ?? false
    readonly property int gap: !held ? -1
                             : placing ? home
                             : kept ? Math.min(rawGap, keptOthers)
                             : rawGap <= keptOthers ? rawGap : home

    onPlacingChanged: if (placing) leftDock = true

    function begin(dragged: var, width: real, at: point): void {
        copyDrawn = false
        ++begun
        app = dragged
        room = width
        origin = at
        travel = Qt.point(0, 0)
    }

    function land(at: point): void {
        landingAt = at
        placing = false
        landing = true
    }

    function vanish(): void {
        vanishing = true
        landing = true
    }

    function end(): void {
        held = false
        leftDock = false
        copyDrawn = false
        landing = false
        vanishing = false
        placing = false
        app = null
    }
}
