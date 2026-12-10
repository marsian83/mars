pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool hibernated: flow.repair?.unlocked?.hibernated === true
    readonly property var choices: ["fix_startup", "undo", "reinstall", "terminal", "save_log"]
        .filter(id => !hibernated || id === "save_log")
        .map(id => ({ id: id, name: InstallerWords.repair.actions[id], sub: InstallerWords.repair.actionLines[id] }))
    property string chosen: ""
    readonly property string action: choices.some(entry => entry.id === chosen) ? chosen : choices[0].id

    title: InstallerWords.repair.actionsTitle
    line: hibernated ? InstallerWords.repair.hibernated : InstallerWords.repair.actionsLine(flow.repairMars?.model ?? "")
    nextText: InstallerWords.repair.next[action]
    nextEnabled: Engine.connected && !RepairTerminal.running
    extraText: InstallerWords.repair.leave
    onExtraClicked: flow.leaveRepair()
    first: list
    onProceeded: {
        switch (action) {
        case "fix_startup":
            busy = true
            flow.orderRepair({ kind: "fix_startup" }, () => page.busy = false)
            return
        case "undo":
            flow.go("repairUndo")
            return
        case "reinstall":
            flow.go("repairReinstall")
            return
        case "terminal":
            busy = true
            flow.openTerminal(() => page.busy = false)
            return
        case "save_log":
            flow.saveLogFrom(list)
            return
        }
    }

    Connections {
        target: RepairTerminal
        function onFailedToStart(): void {
            page.flow.toast.offer(InstallerWords.repair.terminalFailed)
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
            visible: RepairTerminal.running
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.repair.terminalOpen
        }
    }
}
