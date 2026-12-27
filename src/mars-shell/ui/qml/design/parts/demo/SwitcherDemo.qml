pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: demo

    property var choice: null

    readonly property string style: choice?.key ?? ""
    readonly property bool drawn: style !== "none"
    readonly property bool playing: OnScreen.shown
    readonly property bool still: Tokens.reducedMotion
    readonly property list<string> apps: ["editor", "browser", "chat", "terminal"]
    readonly property var corners: [[0.06, 0.1], [0.92, 0], [0.98, 0.94], [0.2, 1]]
    readonly property rect area: Qt.rect(Tokens.demoGapsOut, Tokens.demoBarHeight + Tokens.demoGapsOut,
        width - 2 * Tokens.demoGapsOut, height - Tokens.demoBarHeight - 2 * Tokens.demoGapsOut)
    readonly property size windowSize: Qt.size(Math.round(area.width * 0.42), Math.round(area.height * 0.6))
    readonly property int steps: 3
    readonly property int firstMs: 350
    readonly property int stepMs: 750
    readonly property int restMs: 1000

    property list<int> lastUsed: [0, 1, 2, 3]
    property list<int> listed: [0, 1, 2, 3]
    property list<int> stacked: [3, 2, 1, 0]
    property int at: 0
    property bool held: false

    function begin(): void {
        clock.stop()
        held = false
        light.jump(0)
        if (still) {
            step()
            return
        }
        clock.interval = firstMs
        clock.start()
    }
    function step(): void {
        if (!held) {
            listed = lastUsed
            at = 1
            held = true
        } else
            at += 1
        if (!drawn)
            raise(listed[at])
    }
    function letGo(): void {
        const chosen = listed[at]
        held = false
        lastUsed = [chosen].concat(lastUsed.filter(window => window !== chosen))
        raise(chosen)
    }
    function raise(window: int): void {
        stacked = stacked.filter(other => other !== window).concat([window])
    }
    function advance(): void {
        if (held && at === steps)
            letGo()
        else
            step()
        clock.interval = held ? stepMs : restMs
        clock.start()
    }

    onStyleChanged: if (playing) begin()
    onPlayingChanged: playing ? begin() : clock.stop()
    onStillChanged: if (playing) begin()
    Component.onCompleted: if (playing) begin()

    Timer { id: clock; onTriggered: demo.advance() }
    Spring { id: light; feel: Feels.fade; target: demo.held && demo.drawn ? 1 : 0 }

    DemoStage {
        anchors.fill: parent

        DemoBar {
            width: demo.width
            height: Tokens.demoBarHeight
            workspace: 0
            occupied: [0]
        }
        Repeater {
            model: demo.apps
            DemoWindow {
                required property string modelData
                required property int index
                app: modelData
                place: Qt.rect(demo.area.x + demo.corners[index][0] * (demo.area.width - demo.windowSize.width),
                               demo.area.y + demo.corners[index][1] * (demo.area.height - demo.windowSize.height),
                               demo.windowSize.width, demo.windowSize.height)
                focused: demo.stacked[demo.stacked.length - 1] === index
                solid: true
                z: demo.stacked.indexOf(index)
            }
        }
        Loader {
            anchors.fill: parent
            z: demo.apps.length
            active: demo.held && demo.drawn || light.value > 0
            opacity: light.value
            sourceComponent: DemoSwitcher {
                style: demo.style
                apps: demo.listed.map(window => demo.apps[window])
                picked: demo.at
                windowSize: demo.windowSize
            }
        }
    }
}
