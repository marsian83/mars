pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property UpdateHistoryState history
    required property Menu menu
    required property var run

    function restart(from: Item): void {
        menu.confirm(from, "Restart", "Restart now? Save your work first.", () => row.run("session.reboot", {}, null))
    }
    function keep(): void {
        keeping.run(null, done => row.run("history.cancel", {}, done))
    }

    InFlight { id: keeping }

    visible: history.armed
    titleLines: 2
    title: history.armedWords
    busy: keeping.running
    trail: Component {
        Row {
            spacing: Tokens.controlGap
            Button {
                anchors.verticalCenter: parent.verticalCenter
                filled: true
                enabled: !keeping.running
                text: row.history.keepAction
                onClicked: row.keep()
            }
            Button {
                id: restartButton
                anchors.verticalCenter: parent.verticalCenter
                kind: "primary"
                enabled: !keeping.running
                text: "Restart Now"
                onClicked: row.restart(restartButton)
            }
        }
    }
}
