pragma ComponentBehavior: Bound
import QtQuick

RequestDialog {
    id: dialog

    readonly property bool filled: address.text.trim() !== ""

    function submit(): void {
        if (!filled || sending)
            return
        send("printers.add", { address: address.text })
    }

    title: "Add a printer by address"
    firstFocus: address
    onEmptied: address.clear()

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: "For a printer that doesn’t show up on its own, common at offices and colleges. You’ll be asked for your password."
    }
    Field {
        id: address
        objectName: "printers.add.address"
        width: parent.width
        placeholder: "printer.example.org or 192.168.1.20"
        enabled: !dialog.sending
        onAccepted: dialog.submit()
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
