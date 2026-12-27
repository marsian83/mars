pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    property bool sending: false
    property int openings: 0
    signal added()

    function begin(): void {
        sending = false
        ++openings
        apps.load("startup.apps")
        open()
    }
    function choose(app: var): void {
        if (sending)
            return
        sending = true
        apps.failure = ""
        const opening = openings
        Core.call("startup.add", { app: app.id }, (ok, reply) => dialog.answered(opening, ok, reply))
    }
    function answered(opening: int, ok: bool, reply: var): void {
        if (opening === openings)
            settle(ok, reply)
        if (ok)
            added()
    }
    function settle(ok: bool, reply: var): void {
        sending = false
        if (ok) {
            close()
            return
        }
        apps.failure = Format.failure(reply)
        shake()
    }

    title: "Add an app"
    firstFocus: apps
    buttons: Button {
        text: "Cancel"
        onClicked: dialog.dismiss()
    }

    AppPickList {
        id: apps
        width: parent.width
        enabled: !dialog.sending
        emptyText: "No more apps to add"
        onPicked: app => dialog.choose(app)
    }
}
