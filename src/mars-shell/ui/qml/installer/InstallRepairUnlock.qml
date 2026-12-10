pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var mars: flow.repairMars
    readonly property bool typed: secret.text !== ""
    property string problem: ""

    title: InstallerWords.repair.unlockTitle(mars?.model ?? "")
    line: InstallerWords.repair.unlockLine
    nextText: InstallerWords.repair.unlock
    nextEnabled: typed && mars !== null && Engine.connected
    nextWhy: InstallerWords.repair.typeFirst
    first: secret
    onProceeded: {
        busy = true
        problem = ""
        Engine.send("repair", { action: { kind: "unlock", disk: mars.disk, secret: secret.text } }, (ok, reply) => {
            page.busy = false
            secret.text = ""
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                secret.forceActiveFocus()
                return
            }
            page.flow.go("repairActions")
        })
    }

    Pending {
        id: slow
        active: page.busy
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallField {
            id: secret
            width: parent.width
            label: InstallerWords.repair.secret
            password: true
            bad: page.problem !== ""
            note: page.problem
            onEdited: page.problem = ""
        }
        Row {
            visible: slow.shown
            spacing: Tokens.gap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                spinning: parent.visible
            }
            Txt {
                role: "sub"
                text: InstallerWords.repair.unlocking
            }
        }
    }
}
