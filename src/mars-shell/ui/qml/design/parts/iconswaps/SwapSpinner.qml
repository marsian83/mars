pragma ComponentBehavior: Bound
import QtQuick

Spinner {
    id: spinner

    required property IconSwap icon
    property real curled: 1
    readonly property real wholeSweep: 0.75
    readonly property real inkAlpha: 0.55
    readonly property real shownFrom: 0.02

    x: -width / 2
    y: -height / 2
    scale: 1 / icon.unit
    visible: curled > shownFrom
    spinning: true
    sweep: wholeSweep * curled
    color: Theme.alpha(Theme.fg, Math.min(1, inkAlpha / Math.max(inkAlpha, icon.strength)))
}
