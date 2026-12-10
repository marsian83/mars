pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property string why: flow.away

    title: InstallerWords.away.titles[why] ?? ""
    line: why === "refused" ? InstallerCodeWords.replyWords({ refused: Engine.refusedHello }) : InstallerWords.away.lines[why] ?? ""
    backShown: false
    nextShown: why === "elsewhere"
    nextText: InstallerWords.away.takeOver
    actions: why === "elsewhere" ? [] : [{ id: "quit", text: InstallerWords.away.quit }, { id: "power_off", text: InstallerWords.finish.actions.power_off }]
    onProceeded: flow.takeOver()
    onActed: action => {
        if (action === "quit")
            Qt.quit()
        else
            Host.powerOff()
    }

    Connections {
        target: Host
        function onPowerOffRefused(): void {
            page.flow.toast.offer(InstallerWords.away.powerOffRefused)
        }
    }

    Row {
        visible: page.why === "lost"
        spacing: Tokens.gap
        Spinner {
            anchors.verticalCenter: parent.verticalCenter
            spinning: parent.visible
        }
        Txt {
            role: "sub"
            text: InstallerWords.away.waiting
        }
    }
}
