pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: driverCard

    required property var device
    required property DriverChanges changes
    required property bool held
    readonly property string deviceId: device.id ?? ""
    readonly property var card: device.card ?? ({})
    readonly property var actions: card.actions ?? []
    readonly property string note: card.note ?? ""
    readonly property bool working: deviceId !== "" && changes.turns && changes.busyDevice === deviceId
    readonly property int workingAction: working ? actionThatWorks() : -1
    signal acted(var action, Item from)

    function actionThatWorks(): int {
        const asked = actions.findIndex(action => action.choice === driverCard.changes.busyChoice)
        return asked >= 0 ? asked : actions.findIndex(action => action.do === "change")
    }
    function choiceOf(action: var): var {
        return (device.choices ?? []).find(choice => choice.id === action.choice) ?? ({})
    }
    function blockedWords(action: var, works: bool): string {
        if (action.do === "change")
            return changes.blockedWords(works, choiceOf(action))
        return changes.turns || held ? "Another driver change is under way" : ""
    }

    Header { text: driverCard.device.heading ?? ""; above: Tokens.groupGap }
    SettingsGroup {
        Item {
            width: parent.width
            height: words.height + 2 * Tokens.pad

            Column {
                id: words
                x: Tokens.pad
                y: Tokens.pad
                width: parent.width - 2 * x
                spacing: Tokens.gap

                Txt {
                    width: parent.width
                    role: "strong"
                    wrapMode: Text.Wrap
                    text: driverCard.device.name ?? ""
                }
                Txt {
                    width: parent.width
                    wrapMode: Text.Wrap
                    text: driverCard.card.text ?? ""
                }
                RowNote {
                    width: parent.width
                    visible: driverCard.note !== ""
                    text: driverCard.note
                }
                Item {
                    width: parent.width
                    height: Math.max(stage.height, buttons.height)
                    visible: driverCard.actions.length > 0

                    RowNote {
                        id: stage
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - buttons.width - Tokens.gap
                        visible: driverCard.working
                        text: Format.storeStage(driverCard.changes.job ?? ({}))
                    }
                    Row {
                        id: buttons
                        anchors.right: parent.right
                        spacing: Tokens.controlGap

                        Repeater {
                            model: driverCard.actions.length
                            ProgressButton {
                                id: actionButton
                                required property int index
                                readonly property var action: driverCard.actions[index] ?? ({})
                                readonly property bool works: index === driverCard.workingAction
                                readonly property var job: works && driverCard.changes.jobRuns ? driverCard.changes.job : ({})
                                width: works ? implicitWidth : pillWidth
                                visible: works || !driverCard.working
                                squared: true
                                label: action.label ?? ""
                                primary: action.primary === true
                                busy: works
                                progress: job.fraction ?? -1
                                cancellable: job.cancellable === true
                                blocked: driverCard.blockedWords(action, works)
                                tip: blocked
                                onClicked: driverCard.acted(action, actionButton)
                                onCancelled: driverCard.changes.cancel()
                            }
                        }
                    }
                }
            }
        }
    }
}
