pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var failure: flow.failure ?? ({})
    readonly property string shows: flow.failed ? "fail" : flow.done ? "ready" : "wait"
    readonly property var offered: failure.actions ?? []
    readonly property string primary: offered.includes("retry") ? "retry" : offered.includes("cancel") ? "cancel" : "power_off"
    readonly property bool copyStopped: failure.step === "write_image"
    readonly property var changes: (failure.disk_effect?.changes ?? [])
        .filter(change => InstallerCodeWords.change(change) !== "")

    title: shows === "fail" ? (copyStopped ? InstallerWords.finish.failCopy : InstallerWords.finish.failOther)
         : shows === "ready" ? InstallerWords.finish.ready : ""
    line: shows === "fail" ? InstallerCodeWords.failureLine(failure)
        : shows === "ready" ? InstallerWords.finish.readyLine(flow.plan?.encrypt === true) : ""
    backShown: false
    nextShown: shows !== "wait"
    nextText: shows === "ready" ? InstallerWords.finish.restart : InstallerWords.finish.actions[primary]
    nextTone: shows === "fail" && primary === "cancel" ? "danger" : ""
    actions: shows !== "fail" ? []
        : ["cancel", "save_log"].filter(action => page.offered.includes(action) && action !== page.primary)
            .map(action => ({ id: action, text: InstallerWords.finish.actions[action] }))
    onActed: (action, button) => {
        if (action === "save_log")
            flow.saveLogFrom(button)
        else
            flow.request(step, action, {}, "")
    }
    onProceeded: {
        if (shows === "ready")
            flow.sendFinal("restart")
        else if (primary === "power_off")
            flow.sendFinal("power_off")
        else
            flow.request(step, primary, {}, "")
    }

    Fade {
        parent: page
        anchors.fill: parent
        current: page.shows === "wait"

        Pending {
            id: slow
            active: page.shows === "wait"
        }
        Row {
            anchors.centerIn: parent
            visible: slow.shown
            spacing: Tokens.gap
            Accessible.role: Accessible.StaticText
            Accessible.name: InstallerWords.finish.waiting
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                spinning: parent.visible
            }
            Txt {
                role: "sub"
                text: InstallerWords.finish.waiting
            }
        }
    }

    Column {
        id: card
        width: page.bodyWidth
        visible: page.shows !== "wait"
        spacing: Tokens.gap

        Txt {
            width: parent.width
            visible: page.shows === "ready" && page.flow.secureBoot
            role: "strong"
            wrapMode: Text.Wrap
            text: InstallerWords.finish.secureBoot
        }
        Group {
            width: parent.width
            visible: page.shows === "ready"
            SettingsRow {
                visible: page.flow.doneAt > 0 && page.flow.lockedAt > 0
                title: InstallerWords.finish.took
                value: page.flow.doneAt > 0 && page.flow.lockedAt > 0 ? Format.duration((page.flow.doneAt - page.flow.lockedAt) / 1000) : ""
                valueNum: true
            }
            SettingsRow {
                title: InstallerWords.finish.checked
                value: InstallerWords.finish.checks
            }
        }
        Txt {
            width: parent.width
            visible: page.shows === "ready"
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.finish.private_
        }
        Group {
            width: parent.width
            visible: page.shows === "fail"
            SettingsRow {
                title: InstallerWords.finish.answersKept
                value: InstallerWords.finish.kept
            }
            Repeater {
                model: page.changes.slice(0, Tokens.installerLostShown)
                SettingsRow {
                    required property var modelData
                    lead: Tokens.glyphDrive
                    title: InstallerCodeWords.change(modelData)
                }
            }
        }
        Txt {
            width: parent.width
            visible: page.shows === "fail"
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.finish.hint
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
