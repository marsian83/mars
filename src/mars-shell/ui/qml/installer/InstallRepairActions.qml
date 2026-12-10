pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool hibernated: flow.repairs.repair?.unlocked?.hibernated === true
    readonly property var choices: ["fix_startup", "undo", "reinstall", "terminal", "save_log"]
        .filter(id => !hibernated || id === "save_log")
        .map(id => ({ id: id, name: InstallerWords.repair.actions[id], sub: InstallerWords.repair.actionLines[id] }))
    property string chosen: ""
    readonly property string action: choices.some(entry => entry.id === chosen) ? chosen : choices[0].id

    title: InstallerWords.repair.actionsTitle
    line: hibernated ? InstallerWords.repair.hibernated : InstallerWords.repair.actionsLine(flow.repairs.mars?.model ?? "")
    nextText: InstallerWords.repair.next[action]
    nextEnabled: Engine.connected && !flow.repairs.terminalOpen
    actions: flow.repairs.terminalOpen ? [{ id: "close_terminal", text: InstallerWords.repair.closeTerminal }]
                                       : [{ id: "leave", text: InstallerWords.repair.leave }]
    onActed: action => {
        if (action === "close_terminal")
            flow.repairs.closeTerminal()
        else
            flow.repairs.leave()
    }
    first: list
    onProceeded: {
        switch (action) {
        case "fix_startup":
            flow.repairs.order({ kind: "fix_startup" })
            return
        case "undo":
            flow.go("repairUndo")
            return
        case "reinstall":
            flow.go("repairReinstall")
            return
        case "terminal":
            flow.repairs.send({ kind: "open_terminal" }, "")
            return
        case "save_log":
            flow.saveLogFrom(list)
            return
        }
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallOptionList {
            id: list
            entries: page.choices
            chosen: page.action
            name: InstallerWords.repair.actionsList
            subOf: entry => entry.sub
            onChose: entry => page.chosen = entry.id
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.flow.repairs.terminalOpen
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.repair.terminalOpen(page.flow.repairs.repair?.terminal?.vt ?? 0)
        }
        Txt {
            width: parent.width
            visible: page.flow.repairs.terminalFailure !== null && !page.flow.repairs.terminalOpen
            role: "danger"
            wrapMode: Text.Wrap
            text: page.flow.repairs.terminalFailure ? InstallerCodeWords.failureLine(page.flow.repairs.terminalFailure) : ""
        }
        Txt {
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
