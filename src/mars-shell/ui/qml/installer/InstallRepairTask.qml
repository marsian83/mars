pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var task: flow.repair?.task ?? null
    readonly property string job: task?.job ?? ""
    readonly property string shows: flow.repairTaskState
    readonly property var soFar: task?.status?.progress ?? null
    readonly property bool restarting: flow.restart === "asked"

    title: shows === "running" ? InstallerCodeWords.jobs.running[job] ?? ""
         : shows === "done" ? InstallerCodeWords.jobs.done[job] ?? ""
         : shows === "failed" ? InstallerCodeWords.jobs.failed[job] ?? ""
         : ""
    line: shows === "done" ? (restarting ? InstallerWords.repair.restarting : InstallerCodeWords.jobs.doneLines[job] ?? "")
        : shows === "failed" ? InstallerCodeWords.failureLine(task.status.failure)
        : ""
    nextShown: shows === "done" && !restarting
    nextText: InstallerWords.repair.restart
    extraText: shows === "failed" ? InstallerWords.finish.saveLog : ""
    onExtraClicked: button => flow.saveLogFrom(button)
    onProceeded: flow.askRestart()

    Column {
        width: page.bodyWidth
        visible: page.shows === "running"
        spacing: Tokens.gap

        Row {
            spacing: Tokens.gap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                spinning: page.shows === "running"
            }
            Txt {
                role: "sub"
                text: InstallerWords.repair.taskWait
            }
        }
        ProgressLine {
            width: parent.width
            visible: page.soFar !== null
            progress: page.soFar ? page.soFar.done / Math.max(1, page.soFar.total) : 0
        }
    }
}
