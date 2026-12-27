pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: pane

    required property Item behind
    required property rect place
    required property real corner
    required property string name
    required property real zoom
    property var look: null
    property bool focused: false
    property bool solid: false
    property bool shown: true

    readonly property real groundTarget: pane.solid ? 1
        : ((pane.focused ? pane.look?.focused : pane.look?.others ?? pane.look?.focused) ?? 100) / 100

    opacity: Math.max(0, appear.value)
    visible: opacity > 0.01

    Spring { id: atX; feel: Feels.glide; target: pane.place.x }
    Spring { id: atY; feel: Feels.glide; target: pane.place.y }
    Spring { id: across; feel: Feels.glide; target: pane.place.width }
    Spring { id: down; feel: Feels.glide; target: pane.place.height }
    Spring { id: rounding; feel: Feels.glide; target: pane.corner }
    Spring { id: groundSpring; essential: true; feel: Feels.glide; target: pane.groundTarget }
    Spring { id: appear; feel: Feels.fade; target: pane.shown ? 1 : 0 }

    GlassPane {
        behind: pane.behind
        area: Qt.rect(atX.value / pane.behind.width, atY.value / pane.behind.height,
            Math.max(0, across.value) / pane.behind.width, Math.max(0, down.value) / pane.behind.height)
        corner: Math.max(0, rounding.value)
        look: pane.solid ? null : pane.look
        focused: pane.focused
        ground: groundSpring.value
    }
    DeskContent {
        x: atX.value
        y: atY.value
        width: Math.max(0, across.value)
        height: Math.max(0, down.value)
        name: pane.name
        zoom: pane.zoom
    }
}
