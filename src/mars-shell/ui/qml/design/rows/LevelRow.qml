pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: level
    property real amount: 0
    property bool muted: false
    signal moved(real value)
    signal released()

    readonly property real mutedOpacity: 0.5

    valueNum: true
    size: "short"
    leadBesideBelow: true
    below: Component {
        RowSlider {
            objectName: level.objectName + ".slider"
            from: 0; to: 1; step: 0.02
            value: Math.min(1, level.amount)
            opacity: level.muted ? level.mutedOpacity : 1
            onMoved: v => level.moved(v)
            onReleased: level.released()
        }
    }
}
