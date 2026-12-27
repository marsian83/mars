pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    property string notice: ""
    property bool sending: false
    property int opening: 0
    property string protocol: "tcp"
    readonly property bool filled: ports.text.trim() !== ""
    readonly property var protocols: [{ key: "tcp", name: "TCP" }, { key: "udp", name: "UDP" }, { key: "both", name: "Both" }]

    signal refusedLate(var reply)

    function ask(): void {
        opening += 1
        sending = false
        notice = ""
        protocol = "tcp"
        ports.clear()
        portName.clear()
        open()
    }
    function submit(): void {
        if (!filled || sending)
            return
        notice = ""
        sending = true
        const sentIn = opening
        const asked = { ports: ports.text.trim(), name: portName.text.trim(), protocol: protocol }
        Core.call("firewall.allow", asked, (ok, reply) => dialog.answered(sentIn, ok, reply))
    }
    function answered(sentIn: int, ok: bool, reply: var): void {
        if (!isOpen || sentIn !== opening) {
            if (!ok)
                refusedLate(reply)
            return
        }
        sending = false
        if (ok) {
            close()
            return
        }
        notice = Format.failure(reply)
        shake()
    }

    title: "Allow a port"
    firstFocus: ports

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: "It opens on trusted networks. You can open it on public ones in the list."
    }
    Field {
        id: ports
        objectName: "firewall.allow.ports"
        width: parent.width
        placeholder: "Port, or a range like 27015-27030"
        enabled: !dialog.sending
        onAccepted: portName.focusField()
    }
    Field {
        id: portName
        objectName: "firewall.allow.name"
        width: parent.width
        placeholder: "Name (optional)"
        enabled: !dialog.sending
        onAccepted: dialog.submit()
    }
    Segmented {
        Accessible.name: "Protocol"
        objectName: "firewall.allow.protocol"
        enabled: !dialog.sending
        choices: dialog.protocols
        chosen: dialog.protocol
        onPicked: key => dialog.protocol = key
    }
    Txt {
        width: parent.width
        height: Math.max(Tokens.authStatusHeight, implicitHeight)
        role: dialog.notice !== "" ? "danger" : "caption"
        wrapMode: Text.Wrap
        text: dialog.notice
    }

    buttons: [
        Button {
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            kind: "primary"
            text: "Allow"
            enabled: dialog.filled && !dialog.sending
            onClicked: dialog.submit()
        }
    ]
}
