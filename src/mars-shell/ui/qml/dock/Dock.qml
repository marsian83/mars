pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: dock

    property var standIn: null
    property bool tucked: false
    property bool covered: false
    readonly property Topic topic: Topic { name: Core.catalog.indexOf("dock") >= 0 ? "dock" : "" }
    readonly property var told: standIn ?? topic.data
    property var state: ({})
    readonly property bool floating: !!dock.state.shown
    readonly property bool shown: floating && !tucked
    property bool made: false
    readonly property var flashedFor: new Set()
    readonly property DockSurface surface: placed.object as DockSurface
    readonly property var surfaces: surface?.surfaces ?? []
    readonly property real slabWidth: shown ? surface?.slabWidth ?? 0 : 0

    onFloatingChanged: {
        if (floating)
            made = true
        else
            Qt.callLater(letGo)
    }

    function iconCentres(): var {
        return shown ? surface?.iconCentres() ?? ({}) : ({})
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

    readonly property Binding follows: Binding {
        target: dock
        property: "state"
        value: dock.told
        when: !(dock.surface?.carrying ?? false)
        restoreMode: Binding.RestoreNone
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
            flashedFor: dock.flashedFor
            covered: dock.covered
        }
    }
}
