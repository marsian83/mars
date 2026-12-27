import QtQuick

Item {
    id: scene

    property var app: facts.listed[0]
    property int ringChanges: 0
    readonly property alias removal: removal
    readonly property alias flow: flow
    readonly property alias menu: menu
    readonly property alias extensions: extensions
    property alias listed: facts.listed

    function partOf(kind: string): QtObject {
        return Array.from(flow.data).find(part => part.kind === kind) ?? null
    }
    function press(): void {
        removal.ask(scene)
    }

    AppsFacts {
        id: facts
        listed: [{ id: "a", name: "Atlas", package: "atlas", removable: true }, { id: "b", name: "Bolt", package: "bolt", removable: true }]
    }
    Menu { id: menu }
    AppRemoval {
        id: removal
        menu: menu
        facts: facts
        app: scene.app
        shown: true
        onWorkingChanged: scene.ringChanges++
    }
    ExtensionJobs {
        id: extensions
        menu: menu
        installed: []
        names: ["Maps", "Notes"]
        offered: ["pkg:maps", "pkg:notes"]
        shown: true
        needed: true
    }
    PlanFlow {
        id: flow
        ownsEveryJob: false
    }
}
