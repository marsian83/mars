pragma ComponentBehavior: Bound
import QtQuick

RequestDialog {
    id: dialog

    readonly property bool filled: current.text !== "" && fresh.text !== "" && again.text !== ""

    function submit(): void {
        if (!filled || sending)
            return
        if (fresh.text !== again.text) {
            notice = "The new passwords don’t match."
            again.clear()
            again.focusField()
            shake()
            return
        }
        send("users.password", { old: current.text, new: fresh.text })
    }

    title: "Change password"
    firstFocus: current
    onEmptied: {
        current.clear()
        fresh.clear()
        again.clear()
    }
    onRefused: reply => {
        if (reply.code === "wrong_password") {
            current.clear()
            current.focusField()
        } else {
            fresh.clear()
            again.clear()
            fresh.focusField()
        }
    }

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: "If your keyring opens with your current password, it opens with the new one from now on."
    }
    Field {
        id: current
        objectName: "users.password.current"
        width: parent.width
        password: true
        placeholder: "Current password"
        enabled: !dialog.sending
        onAccepted: fresh.focusField()
    }
    Field {
        id: fresh
        objectName: "users.password.new"
        width: parent.width
        password: true
        placeholder: "New password"
        enabled: !dialog.sending
        onAccepted: again.focusField()
    }
    Field {
        id: again
        objectName: "users.password.again"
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
        text: dialog.sending ? "Checking…" : dialog.notice
    }

    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            kind: "primary"
            text: "Change password"
            enabled: dialog.filled && !dialog.sending
            onClicked: dialog.submit()
        }
    ]
}
