pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: dock

    property var standIn: null
    property bool tucked: false
    readonly property Topic topic: Topic { name: Core.catalog.indexOf("dock") >= 0 ? "dock" : "" }
    readonly property var state: standIn ?? topic.data
    readonly property bool floating: !!dock.state.shown
    readonly property bool shown: floating && !tucked
    property bool made: false
    readonly property DockSurface surface: placed.object as DockSurface
    readonly property var surfaces: surface?.surfaces ?? []

    onFloatingChanged: {
        if (floating)
            made = true
        else
            Qt.callLater(letGo)
    }

    function letGo(): void {
        if (!floating && !(surface?.shown ?? false))
            made = false
    }

    function toggle(args: var): void {
        tucked = !tucked
    }
    function open(args: var): void {
        tucked = false
    }
    function close(): void {
        tucked = true
    }

    readonly property Connections away: Connections {
        target: dock.surface

        function onShownChanged(): void {
            Qt.callLater(dock.letGo)
        }
    }

    readonly property Instantiator placed: Instantiator {
        model: dock.made ? 1 : 0
        delegate: DockSurface {
            apps: dock.state.apps ?? []
            wanted: dock.shown
        }
    }
}
