pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var found: Engine.unfinished.found ?? null
    readonly property bool leavingForgets: InstallerWords.unfinished.leavingForgets.includes(found?.stage ?? "")
    readonly property var offers: (found?.offers ?? []).map(action => action === "leave" && leavingForgets
        ? { id: action, name: InstallerWords.unfinished.leaveForgotten.name, sub: InstallerWords.unfinished.leaveForgotten.line }
        : { id: action, name: InstallerWords.unfinished.actions[action] ?? InstallerWords.unfinished.unknownAction,
            sub: InstallerWords.unfinished.actionLines[action] ?? "" })
    property string chosen: ""
    readonly property string action: offers.some(entry => entry.id === chosen) ? chosen : offers[0]?.id ?? ""
    property bool warned: false

    title: found ? InstallerWords.unfinished.title(found.model) : InstallerWords.unfinished.looking
    line: InstallerWords.unfinished.stages[found?.stage ?? ""] ?? ""
    nextText: warned ? InstallerWords.unfinished.removeAnyway : InstallerWords.unfinished.next[action] ?? InstallerWords.next
    nextTone: action === "remove" ? "danger" : ""
    nextEnabled: action !== "" && Engine.connected
    backShown: false
    actions: [{ id: "repair", text: InstallerWords.repair.link }]
    onActed: flow.repairs.start()
    first: offers.length > 0 ? list : null
    onProceeded: {
        if (action === "remove" && !warned) {
            warned = true
            return
        }
        flow.request(step, "unfinished", { action: action }, "")
    }

    Pending {
        id: slow
        active: page.busy
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallOptionList {
            id: list
            visible: page.offers.length > 0
            entries: page.offers
            chosen: page.action
            name: InstallerWords.unfinished.list
            subOf: entry => entry.sub
            onChose: entry => {
                page.chosen = entry.id
                page.warned = false
                page.flow.setProblem(page.step, "")
            }
            onEntered: page.proceed()
        }
        Row {
            visible: slow.shown || !page.found
            spacing: Tokens.gap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                spinning: parent.visible
            }
            Txt {
                role: "sub"
                text: page.found ? InstallerWords.unfinished.working : InstallerWords.unfinished.looking
            }
        }
        Txt {
            width: parent.width
            visible: page.warned || page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem !== "" ? page.problem : InstallerWords.unfinished.removeWarning
        }
    }
}
