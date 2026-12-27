pragma ComponentBehavior: Bound
import QtQuick

ProgressButton {
    id: driverButton

    required property DriverChanges changes
    required property string device
    required property var choice
    readonly property string choiceId: choice.id ?? ""
    readonly property bool working: changes.turns && changes.works(device, choiceId)
    readonly property var job: changes.jobOf(device, choiceId)
    readonly property var actionWords: ({ use: "Use", install: "Install", remove: "Remove" })

    squared: true
    label: actionWords[choice.action] ?? ""
    primary: choice.recommended === true && (choice.action === "install" || choice.action === "use")
    busy: working
    progress: working && job.fraction !== null && job.fraction !== undefined ? job.fraction : -1
    cancellable: working && job.cancellable === true
    blocked: changes.blockedWords(working, choice)
    onClicked: changes.change(device, choice)
    onCancelled: changes.cancel()
}
