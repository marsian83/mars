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
    onProceeded: flow.takeOver()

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
