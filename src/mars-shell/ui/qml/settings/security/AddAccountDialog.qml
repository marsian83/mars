pragma ComponentBehavior: Bound
import QtQuick

RequestDialog {
    id: dialog

    property bool nameTyped: false
    property bool admin: false
    readonly property bool filled: userName.text !== "" && newPassword.text !== "" && again.text !== ""

    function suggestedName(full: string): string {
        const words = Format.plain(full).match(/[a-z0-9]+/g) ?? []
        return (words[0] ?? "").replace(/^[0-9]+/, "")
    }
    function submit(): void {
        if (!filled || sending)
            return
        if (newPassword.text !== again.text) {
            notice = "The passwords don’t match."
            again.clear()
            again.focusField()
            shake()
            return
        }
        send("users.add", { full_name: fullName.text, name: userName.text, password: newPassword.text, admin: admin })
    }

    title: "Add someone"
    firstFocus: fullName
    onEmptied: {
        nameTyped = false
        admin = false
        fullName.clear()
        userName.clear()
        newPassword.clear()
        again.clear()
    }

    Field {
        id: fullName
        objectName: "users.add.fullName"
        width: parent.width
        placeholder: "Full name"
        enabled: !dialog.sending
        onEdited: text => {
            if (!dialog.nameTyped)
                userName.setText(dialog.suggestedName(text))
        }
        onAccepted: userName.focusField()
    }
    Field {
        id: userName
        objectName: "users.add.userName"
        width: parent.width
        placeholder: "User name"
        mono: true
        enabled: !dialog.sending
        onEdited: dialog.nameTyped = true
        onAccepted: newPassword.focusField()
    }
    Field {
        id: newPassword
        objectName: "users.add.password"
        width: parent.width
        password: true
        placeholder: "Password"
        enabled: !dialog.sending
        onAccepted: again.focusField()
    }
    Field {
        id: again
        objectName: "users.add.again"
        width: parent.width
        password: true
        placeholder: "Password again"
        enabled: !dialog.sending
        onAccepted: dialog.submit()
    }
    CheckLine {
        width: parent.width
        text: "Administrator: can add people and change the whole system"
        chosen: dialog.admin
        enabled: !dialog.sending
        onToggled: dialog.admin = !dialog.admin
    }
    Txt {
        width: parent.width
        height: Math.max(Tokens.authStatusHeight, implicitHeight)
        role: dialog.notice !== "" ? "danger" : "caption"
        wrapMode: Text.Wrap
        text: dialog.sending ? "Adding…" : dialog.notice
    }

    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            kind: "primary"
            text: "Add"
            enabled: dialog.filled && !dialog.sending
            onClicked: dialog.submit()
        }
    ]
}
