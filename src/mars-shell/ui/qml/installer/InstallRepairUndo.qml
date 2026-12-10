pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var points: (flow.repair?.unlocked?.undo_points ?? []).slice(0, Tokens.installerUndoShown)
    property int chosenNumber: -1
    readonly property var point: points.find(entry => entry.number === chosenNumber) ?? points[0] ?? null
    property bool restartNow: true

    title: InstallerWords.repair.undoTitle
    line: InstallerWords.repair.undoLine
    nextText: restartNow ? InstallerWords.repair.undoAndRestart : InstallerWords.repair.undo
    nextEnabled: point !== null && Engine.connected
    first: points.length > 0 ? list : restartLine
    onProceeded: {
        busy = true
        flow.orderRepair({ kind: "undo_to_snapshot", snapshot: point.number, when: restartNow ? "now" : "next_start" }, () => page.busy = false)
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallOptionList {
            id: list
            visible: page.points.length > 0
            entries: page.points
            chosen: String(page.point?.number ?? "")
            name: InstallerWords.repair.points
            idOf: entry => String(entry.number)
            titleOf: entry => InstallerCodeWords.undoPointTitle(entry)
            subOf: entry => entry.kernel ? InstallerCodeWords.kernelLine(entry.kernel) : ""
            onChose: entry => page.chosenNumber = entry.number
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.points.length === 0
            role: "empty"
            wrapMode: Text.Wrap
            text: InstallerWords.repair.noPoints
        }
        InstallSwitchLine {
            id: restartLine
            width: parent.width
            title: InstallerWords.repair.restartNow
            sub: InstallerWords.repair.restartNowSub
            checked: page.restartNow
            onToggled: on => page.restartNow = on
        }
    }
}
