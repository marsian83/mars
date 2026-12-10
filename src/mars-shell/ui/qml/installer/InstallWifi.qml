pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var networks: Wifi.networks.slice().sort((a, b) => Number(b.connected) - Number(a.connected) || b.bars - a.bars)
        .slice(0, Tokens.installerWifiRowsShown)
    readonly property bool online: Wifi.connected !== ""
    property string asking: ""
    property string problem: ""

    function pick(network: var): void {
        problem = ""
        if (network.connected || Wifi.joining !== "")
            return
        if (network.secure) {
            asking = network.ssid
            return
        }
        asking = ""
        Wifi.join(network.ssid, "")
    }
    function join(password: string): void {
        if (asking === "" || password === "")
            return
        Wifi.join(asking, password)
    }
    function subOf(network: var): string {
        return network.connected ? InstallerWords.wifi.connected
             : Wifi.joining === network.ssid ? InstallerWords.wifi.joining
             : network.secure ? InstallerWords.wifi.secured
             : InstallerWords.wifi.open
    }

    title: InstallerWords.wifi.title
    line: InstallerWords.wifi.line
    nextText: online ? InstallerWords.next : InstallerWords.skip
    nextPrimary: online
    first: networks.length > 0 ? rows : null
    onProceeded: {
        busy = true
        problem = ""
        flow.answer("wifi", { copy_profile: online }, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.forward()
        })
    }

    Binding {
        target: Wifi
        property: "watching"
        value: true
    }
    Connections {
        target: Wifi
        function onJoinChanged(): void {
            if (Wifi.joining === "" && Wifi.failed === "")
                page.asking = ""
        }
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        Txt {
            role: "header"
            text: InstallerWords.wifi.networks
        }
        Row {
            visible: page.networks.length === 0
            spacing: Tokens.gap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: !Wifi.listed
                spinning: visible
            }
            Txt {
                role: "sub"
                text: Wifi.listed ? InstallerWords.wifi.none : InstallerWords.wifi.looking
            }
        }
        Group {
            width: parent.width
            visible: page.networks.length > 0

            RowGroup {
                id: rows
                width: parent.width
                height: column.implicitHeight
                Accessible.name: InstallerWords.wifi.list

                Column {
                    id: column
                    width: parent.width

                    Repeater {
                        model: page.networks

                        InstallChoiceLine {
                            id: row
                            required property var modelData
                            readonly property bool asked: page.asking === modelData.ssid && !modelData.connected
                            title: modelData.ssid
                            sub: page.subOf(modelData)
                            glyph: Tokens.glyphWifiBars[modelData.bars] ?? Tokens.glyphWifi
                            chosen: modelData.connected
                            onClicked: page.pick(modelData)
                            onEntered: page.pick(modelData)
                            below: [
                                Column {
                                    width: row.width - row.textX - 2 * row.padX
                                    visible: row.asked
                                    spacing: Tokens.controlGap
                                    Row {
                                        width: parent.width
                                        spacing: Tokens.gap
                                        Field {
                                            id: passwordField
                                            width: parent.width - joinButton.width - Tokens.gap
                                            password: true
                                            placeholder: InstallerWords.wifi.passwordFor(row.modelData.ssid)
                                            error: Wifi.failed !== ""
                                            onVisibleChanged: if (visible) Qt.callLater(passwordField.focusField)
                                            onKeyPressed: event => {
                                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                                                    event.accepted = true
                                                    page.join(passwordField.text)
                                                } else if (event.key === Qt.Key_Escape) {
                                                    event.accepted = true
                                                    page.asking = ""
                                                    row.forceActiveFocus()
                                                }
                                            }
                                        }
                                        Button {
                                            id: joinButton
                                            kind: "primary"
                                            text: InstallerWords.wifi.join
                                            enabled: passwordField.text !== "" && Wifi.joining === ""
                                            onClicked: page.join(passwordField.text)
                                        }
                                    }
                                    Txt {
                                        width: parent.width
                                        visible: Wifi.failed !== ""
                                        role: "danger"
                                        wrapMode: Text.Wrap
                                        text: InstallerWords.wifi[Wifi.failed] ?? InstallerWords.wifi.join_failed
                                    }
                                }
                            ]
                        }
                    }
                }
            }
        }
        Txt {
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
