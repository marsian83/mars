pragma ComponentBehavior: Bound
import QtQuick

Instantiator {
    id: elsewhere

    required property DockLift carried
    required property var rows
    readonly property var here: monitorNamed(carried.screenName)
    readonly property string others: carried.drag.leftDock && here ? Shell.outputs.filter(output => output !== carried.screenName && monitorNamed(output)).join("\n") : ""

    function monitorNamed(output: string): var {
        return rows.find(monitor => monitor.id === output) ?? null
    }

    model: others === "" ? [] : others.split("\n")
    delegate: DockLiftSurface {
        id: screen

        required property string modelData
        readonly property var monitor: elsewhere.monitorNamed(modelData)

        output: modelData
        shown: true

        DockCopy {
            x: elsewhere.carried.left + (elsewhere.here?.x ?? 0) - (screen.monitor?.x ?? 0)
            y: elsewhere.carried.top + (elsewhere.here?.y ?? 0) - (screen.monitor?.y ?? 0)
            opacity: elsewhere.carried.seen
            drag: elsewhere.carried.drag
            told: elsewhere.carried.told
            bounds: Qt.size(screen.width, screen.height)
        }
    }
}
