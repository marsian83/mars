pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool coreConnected: Core.connected
    property var about: null
    readonly property string version: !about ? "" : about.mars ? marsVersion(about.mars) : (about.os.version ?? "")
    readonly property var hardware: about ? hardwareFacts(about) : []
    readonly property var software: about ? softwareFacts(about) : []

    function read(): void {
        if (!coreConnected)
            return
        run("about.read", {}, (ok, reply) => {
            if (ok)
                page.about = reply
        })
    }
    function marsVersion(mars: var): string {
        return mars.changes ? `Version ${mars.commit}, with local changes` : `Version ${mars.commit}`
    }
    function when(ms: var): string {
        return ms ? Format.shortDate(new Date(ms), "d MMM yyyy") : ""
    }
    function shown(facts: var): var {
        return facts.filter(fact => fact.value !== "")
    }
    function hardwareFacts(about: var): var {
        const cores = about.cores > 0 ? `, ${Format.count(about.cores, "core", "cores")}` : ""
        return shown([
            { label: "Model", value: about.device ?? "" },
            { label: "Processor", value: `${about.processor}${cores}` },
            { label: "Graphics", value: about.graphics.join(", ") },
            { label: "Memory", value: Format.memory(about.memory_bytes) },
            { label: "Storage", value: Format.storage(about.disk.free, about.disk.total) }
        ])
    }
    function softwareFacts(about: var): var {
        return shown([
            { label: "Mars updated", value: when(about.mars?.deployed) },
            { label: "Committed", value: when(about.mars?.committed) },
            { label: "Kernel", value: about.kernel ?? "" },
            { label: "Hyprland", value: about.hyprland ?? "" }
        ])
    }
    function copyText(): string {
        const facts = hardware.concat(software).map(fact => `${fact.label}: ${fact.value}`)
        return [`${about.os.name ?? ""} ${version}`.trim()].concat(facts).join("\n")
    }
    function copy(): void {
        Core.call("clipboard.copy", { text: copyText() }, Core.logged("settings: copy about"))
    }

    titled: false
    Component.onCompleted: read()
    onCoreConnectedChanged: read()

    Topic { id: historyTopic; name: "history" }
    UpdateHistoryState {
        id: historyState
        told: historyTopic.data
    }
    aside: [
        Menu { id: restartMenu },
        ConfirmDialog { id: undoQuestion },
        UpdateHistory {
            id: historySheet
            history: historyState
            asking: undoQuestion
            menu: restartMenu
        }
    ]

    component FactsGroup: SettingsGroup {
        id: group
        required property var facts
        visible: facts.length > 0
        Repeater {
            model: group.facts
            SettingsRow {
                required property var modelData
                title: modelData.label
                sub: modelData.value
            }
        }
    }

    head: AboutHero {
        visible: page.about !== null
        name: page.about ? page.about.os.name ?? "" : ""
        version: page.version
        updated: historyState.updatedWords
        trail: Component {
            CopyButton {
                onCopy: page.copy()
            }
        }
    }
    SettingsGroup {
        visible: historyState.known
        UndoingRow {
            history: historyState
            menu: restartMenu
            run: page.run
        }
        SettingsRow {
            title: "Update History…"
            clickable: true
            onClicked: historySheet.show()
        }
    }
    FactsGroup {
        facts: page.hardware
    }
    Header {
        visible: page.software.length > 0
        text: "Software"
    }
    FactsGroup {
        facts: page.software
    }
}
