pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: drag

    property var app: null
    property bool held: false
    property bool landing: false
    property bool vanishing: false
    property bool copyDrawn: false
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
    readonly property bool removing: held && kept && travel.y < -Tokens.dockRemoveRise
    readonly property int gap: !held ? -1
                             : removing ? home
                             : kept ? Math.min(rawGap, keptOthers)
                             : rawGap <= keptOthers ? rawGap : home

    function begin(dragged: var, width: real, at: point): void {
        app = dragged
        room = width
        origin = at
        travel = Qt.point(0, 0)
        landing = false
        vanishing = false
        copyDrawn = false
    }

    function land(at: point, leaves: bool): void {
        landingAt = at
        vanishing = leaves
        landing = true
    }

    function end(): void {
        held = false
        landing = false
        vanishing = false
        copyDrawn = false
        app = null
    }
}
