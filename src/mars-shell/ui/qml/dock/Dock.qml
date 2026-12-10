pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: dock

    property var standIn: null
    property bool tucked: false
    readonly property Topic topic: Topic { name: Core.catalog.indexOf("dock") >= 0 ? "dock" : "" }
    readonly property var state: standIn ?? topic.data
    readonly property bool shown: !!dock.state.shown && !tucked
    readonly property var surfaces: placed.object ? [placed.object] : []

    function toggle(args: var): void {
        tucked = !tucked
    }
    function open(args: var): void {
        tucked = false
    }
    function close(): void {
        tucked = true
    }

    readonly property Instantiator placed: Instantiator {
        model: dock.shown ? 1 : 0
        delegate: DockSurface {
            apps: dock.state.apps ?? []
        }
    }
}
