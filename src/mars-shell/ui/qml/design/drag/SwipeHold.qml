pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    id: hold

    readonly property int fingersLiftedByMs: 1000
    readonly property bool taken: quiet.running
    property Item swipe: null
    property real strayed: 0

    function take(by: Item): void {
        hold.swipe = by
        hold.strayed = 0
        quiet.restart()
    }
    function keep(pixels: point, strayPx: real): bool {
        hold.strayed = Math.max(0, hold.strayed + Math.abs(pixels.y) - Math.abs(pixels.x))
        if (hold.strayed >= strayPx)
            hold.end()
        else
            quiet.restart()
        return hold.taken
    }
    function end(): void {
        quiet.stop()
        hold.swipe = null
    }

    property Timer quiet: Timer {
        interval: hold.fingersLiftedByMs
        onTriggered: hold.swipe = null
    }
}
