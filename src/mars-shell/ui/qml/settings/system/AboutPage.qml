pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool coreConnected: Core.connected
    readonly property bool seen: OnScreen.shown
    property var about: null

    function read(): void {
        if (!coreConnected || !seen)
            return
        run("about.read", {}, (ok, reply) => {
            if (ok)
                page.about = reply
        })
    }
    function rename(name: string, then: var): void {
        Core.call("about.rename", { name: name }, (ok, reply) => {
            if (ok)
                page.about = Object.assign({}, page.about, { name: reply.name })
            then(ok, reply)
        })
    }

    titled: false
    listShown: about !== null
    onSeenChanged: read()
    onCoreConnectedChanged: read()

    Topic { id: historyTopic; name: "history" }
    Topic { id: screensTopic; name: page.seen ? "arrangement" : "" }
    UpdateHistoryState {
        id: historyState
        told: historyTopic.data
    }
    AboutFacts {
        id: facts
        about: page.about
        updated: historyTopic.data.updated ?? (page.about?.mars.deployed ?? 0) / 1000
        screens: (screensTopic.data.things ?? []).filter(screen => screen.use !== "off")
    }
    aside: [
        Menu { id: restartMenu },
        ConfirmDialog { id: undoQuestion },
        UpdateHistory {
            id: historySheet
            objectName: "about.historySheet"
            history: historyState
            asking: undoQuestion
            menu: restartMenu
        },
        ReportProblem { id: report }
    ]

    component Facts: Repeater {
        SettingsFactRow {
            id: factRow
            required property var modelData
            title: modelData.title
            fact: modelData.fact
            about: modelData.about ?? ""
            below: modelData.used === undefined ? null : usedBar
            Component {
                id: usedBar
                LevelBar { value: factRow.modelData.used; color: Theme.accent }
            }
        }
    }

    head: AboutHero {
        visible: page.about !== null
        name: facts.name
        version: facts.version
        build: facts.checkout
    }
    SettingsGroup {
        UndoingRow {
            history: historyState
            menu: restartMenu
            run: page.run
            onRestartFailed: problem => page.showFailure("session.reboot", problem)
        }
        Facts { model: facts.software }
        SettingsRow {
            visible: historyState.known
            objectName: "about.history"
            title: "Update History…"
            sub: "See past updates, or undo one"
            clickable: true
            onClicked: historySheet.show()
        }
    }
    Header {
        text: "This computer"
        trail: Component { CopyWordsButton { objectName: "about.copy"; words: facts.text } }
    }
    SettingsGroup {
        ComputerNameRow {
            visible: name !== ""
            name: page.about?.name ?? ""
            rename: page.rename
        }
        Facts { model: facts.computer }
    }
    Header { text: "Help" }
    SettingsGroup {
        SettingsRow {
            objectName: "about.report"
            title: "Report a Problem…"
            sub: "Mars collects the details. You check them before anything is sent."
            subLines: 2
            clickable: true
            onClicked: report.begin()
        }
    }
}
