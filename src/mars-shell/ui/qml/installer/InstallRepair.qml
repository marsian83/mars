pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool looking: flow.repairs.repair?.looking ?? true
    readonly property var found: (flow.repairs.repair?.found ?? []).slice(0, Tokens.installerPickShown)
    readonly property var picked: found.find(mars => mars.disk === flow.repairs.disk) ?? found[0] ?? null

    title: InstallerWords.repair.title
    line: InstallerWords.repair.line
    nextText: InstallerWords.repair.open
    nextEnabled: !looking && picked !== null && Engine.connected
    first: found.length > 0 ? list : null
    onProceeded: {
        flow.repairs.disk = picked.disk
        if (picked.encrypted) {
            flow.go("repairUnlock")
            return
        }
        flow.repairs.send({ kind: "unlock", disk: picked.disk }, "repairActions")
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallOptionList {
            id: list
            visible: page.found.length > 0
            entries: page.found
            chosen: page.picked?.disk ?? ""
            name: InstallerWords.repair.list
            idOf: mars => mars.disk
            titleOf: mars => InstallerWords.repair.found(mars.model)
            subOf: mars => mars.encrypted ? InstallerWords.repair.encrypted : InstallerWords.repair.notEncrypted
            captionOf: mars => mars.root_path
            onChose: mars => page.flow.repairs.disk = mars.disk
            onEntered: page.proceed()
        }
        Row {
            visible: page.looking
            spacing: Tokens.gap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                spinning: parent.visible
            }
            Txt {
                role: "sub"
                text: InstallerWords.repair.looking
            }
        }
        Txt {
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
        Txt {
            width: parent.width
            visible: !page.looking && page.found.length === 0
            role: "empty"
            wrapMode: Text.Wrap
            text: InstallerWords.repair.none
        }
    }
}
