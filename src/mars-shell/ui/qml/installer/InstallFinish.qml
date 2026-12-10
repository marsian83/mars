pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var failure: Engine.failure
    readonly property string shows: flow.failed ? "fail" : flow.done ? "ready" : "wait"
    readonly property var actions: failure.actions ?? []
    readonly property bool copyStopped: failure.step === "write_image"
    readonly property var changes: failure.disk_effect?.t === "changed_safely" ? failure.disk_effect.changes ?? [] : []

    title: shows === "fail" ? (copyStopped ? InstallerWords.finish.failCopy : InstallerWords.finish.failOther)
         : shows === "ready" ? InstallerWords.finish.ready : ""
    line: shows === "fail" ? InstallerCodeWords.failureLine(failure)
        : shows === "ready" ? InstallerWords.finish.readyLine(flow.encrypt) : ""
    backShown: false
    nextShown: shows === "ready" || (shows === "fail" && actions.includes("retry"))
    nextText: shows === "ready" ? InstallerWords.finish.restart : InstallerWords.finish.retry
    extraText: shows === "fail" ? InstallerWords.finish.saveLog : ""
    onExtraClicked: button => flow.saveLogFrom(button)
    onShowsChanged: if (shows === "ready") Engine.forgetRecoveryKey()
    onProceeded: {
        if (shows === "ready") {
            Engine.send("restart", {}, (ok, reply) => {
                if (!ok)
                    page.flow.toast.offer(InstallerCodeWords.replyWords(reply))
            })
            return
        }
        busy = true
        Engine.send("retry", {}, (ok, reply) => {
            page.busy = false
            if (ok)
                Engine.forgetFailure()
            else
                page.flow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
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
    }
}
