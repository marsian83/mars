pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: sheet

    required property UpdateHistoryState history
    required property ConfirmDialog asking
    required property Menu menu
    property string failure
    readonly property InFlight arming: InFlight {}
    readonly property KeyOrder pointOrder: KeyOrder {}
    readonly property list<string> pointKeys: history.pointKeys
    readonly property real inset: Tokens.settingsCardPad + Tokens.pad

    function show(): void {
        failure = ""
        open()
    }
    function call(verb: string, args: var, then: var): void {
        failure = ""
        Core.call(verb, args, (ok, reply) => {
            if (then)
                then(ok, reply)
            if (!ok)
                sheet.failure = Format.failure(reply)
        })
    }
    function ask(point: var): void {
        asking.askWithAlternative(history.question(point), history.questionWords(point), history.restartAction(point),
                                  () => sheet.undoTo(point.n, true), "At Next Restart", () => sheet.undoTo(point.n, false))
    }
    function undoTo(n: int, restartAfter: bool): void {
        arming.run(n, done => sheet.call("history.undo_to", { n: n }, (ok, reply) => {
            done(ok, reply)
            if (ok && restartAfter)
                sheet.call("session.reboot", {}, null)
        }))
    }

    title: "Update History"
    onPointKeysChanged: pointOrder.follow(pointKeys)
    Component.onCompleted: pointOrder.follow(pointKeys)
    cardWidth: Math.min(Tokens.updateHistoryWidth, width - 2 * inset - 2 * Tokens.pad)
    firstFocus: doneButton

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: "Mars keeps a copy of the system before each update. Undoing returns apps and system settings to how they were. Your files stay as they are."
    }
    Txt {
        width: parent.width
        visible: text !== ""
        role: "sub"
        wrapMode: Text.Wrap
        text: sheet.history.armed ? "" : sheet.history.blockedWords
    }
    SettingsGroup {
        visible: sheet.history.armed
        UndoingRow {
            history: sheet.history
            menu: sheet.menu
            run: sheet.call
            onRestartFailed: problem => sheet.failure = problem
        }
    }
    ScrollBox {
        id: list
        width: parent.width
        visible: sheet.history.points.length > 0
        maxHeight: Tokens.updateHistoryListMost
        followsFocus: sheet.isOpen
        SettingsGroup {
            width: list.width - list.indicatorRoom
            Repeater {
                model: sheet.pointOrder
                SettingsRow {
                    id: pointRow
                    required property string key
                    readonly property var undoPoint: sheet.history.pointFor(key)
                    readonly property Component acting: Component {
                        Button {
                            filled: true
                            enabled: !sheet.arming.running
                            text: pointRow.undoPoint ? sheet.history.action(pointRow.undoPoint) : ""
                            onClicked: sheet.ask(pointRow.undoPoint)
                        }
                    }
                    titleLines: 2
                    title: undoPoint ? sheet.history.title(undoPoint) : ""
                    sub: undoPoint ? sheet.history.sub(undoPoint) : ""
                    busy: undoPoint ? sheet.arming.runsFor(undoPoint.n) : false
                    trail: sheet.history.offersActions ? acting : null
                }
            }
        }
    }
    Txt {
        width: parent.width
        visible: sheet.history.known && sheet.history.points.length === 0
        horizontalAlignment: Text.AlignHCenter
        role: "empty"
        text: "No updates to undo yet"
    }
    Txt {
        width: parent.width
        visible: text !== ""
        role: "danger"
        wrapMode: Text.Wrap
        text: sheet.failure
    }

    leading: [
        Spinner {
            anchors.verticalCenter: parent.verticalCenter
            spinning: !sheet.history.known || sheet.arming.running
        }
    ]
    buttons: Button {
        id: doneButton
        kind: "primary"
        text: "Done"
        onClicked: sheet.close()
    }
}
