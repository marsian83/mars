pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    required property SettingsPage page
    property string notice: ""
    property bool sending: false
    property int opening: 0

    signal emptied()
    signal refused(var reply)

    function ask(): void {
        opening += 1
        sending = false
        empty()
        open()
    }
    function empty(): void {
        notice = ""
        emptied()
    }
    function send(verb: string, args: var): void {
        const sentIn = opening
        notice = ""
        sending = true
        page.run(verb, args, (ok, reply) => {
            const awaited = dialog.isOpen && dialog.opening === sentIn
            const canceled = !ok && reply.code === "canceled"
            if (!ok && (awaited || canceled))
                dialog.page.showFailure("", "")
            if (awaited)
                dialog.answered(ok, canceled, reply)
        })
    }
    function answered(ok: bool, canceled: bool, reply: var): void {
        if (ok) {
            close()
            return
        }
        sending = false
        if (!canceled) {
            notice = Format.failure(reply)
            refused(reply)
            shake()
        }
    }

    onGone: empty()
}
