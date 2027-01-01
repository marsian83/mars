pragma ComponentBehavior: Bound
import QtQuick

RequestDialog {
    id: dialog

    property int uid: -1
    property string who
    readonly property bool filled: fresh.text !== "" && again.text !== ""

    function askFor(person: int, name: string): void {
        uid = person
        who = name
        ask()
    }
    function submit(): void {
        if (!filled || sending)
            return
        if (fresh.text !== again.text) {
            notice = "The passwords don’t match."
            again.clear()
            again.focusField()
            shake()
            return
        }
        send("users.set_password", { uid: uid, password: fresh.text })
    }

    title: `Set a new password for ${who}`
    firstFocus: fresh
    onEmptied: {
        fresh.clear()
        again.clear()
    }

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: "They sign in with it from now on. Passwords their apps saved open only with the old one."
    }
    Field {
        id: fresh
        objectName: "users.setPassword.new"
        width: parent.width
        password: true
        placeholder: "New password"
        enabled: !dialog.sending
        onAccepted: again.focusField()
    }
    Field {
        id: again
        objectName: "users.setPassword.again"
        width: parent.width
        password: true
        placeholder: "New password again"
        enabled: !dialog.sending
        onAccepted: dialog.submit()
    }
    Txt {
        width: parent.width
        height: Math.max(Tokens.authStatusHeight, implicitHeight)
        role: dialog.notice !== "" ? "danger" : "caption"
        wrapMode: Text.Wrap
        text: dialog.sending ? "Setting it…" : dialog.notice
    }

    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            kind: "primary"
            text: "Set password"
            enabled: dialog.filled && !dialog.sending
            onClicked: dialog.submit()
        }
    ]
}
