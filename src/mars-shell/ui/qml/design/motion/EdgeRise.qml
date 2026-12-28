pragma ComponentBehavior: Bound
import QtQuick

Translate {
    id: rise

    required property bool raised
    required property real depth
    readonly property bool moving: way.running
    readonly property bool up: raised && way.value === 0
    readonly property bool shown: way.value < depth - 0.5
    readonly property real opacity: Tokens.reducedMotion ? Tokens.unit(1 - way.value / Math.max(1, depth)) : 1
    readonly property point riseFeel: raised ? Feels.enter : Feels.leave
    readonly property Spring way: Spring {
        feel: Tokens.reducedMotion ? Feels.fade : rise.riseFeel
        target: rise.raised ? 0 : rise.depth
    }

    y: Tokens.reducedMotion ? 0 : way.value
}
