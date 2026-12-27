pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: edges

    property point ahead: Feels.lead
    property point behind: Feels.trail
    readonly property real left: leftEdge.value
    readonly property real right: rightEdge.value
    readonly property bool placed: leftEdge.target !== rightEdge.target
    readonly property Spring leftEdge: Spring { feel: edges.behind }
    readonly property Spring rightEdge: Spring { feel: edges.ahead }

    function slideTo(left: real, right: real): void {
        const rightward = left > leftEdge.value
        rightEdge.feel = rightward ? ahead : behind
        leftEdge.feel = rightward ? behind : ahead
        leftEdge.target = left
        rightEdge.target = right
    }
    function jumpTo(left: real, right: real): void {
        leftEdge.jump(left)
        rightEdge.jump(right)
    }
    function track(left: real, right: real): void {
        leftEdge.feel = Feels.track
        rightEdge.feel = Feels.track
        leftEdge.target = left
        rightEdge.target = right
    }
}
