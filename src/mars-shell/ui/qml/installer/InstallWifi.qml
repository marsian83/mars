pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var networks: InstallerWifi.networks.slice().sort((a, b) => Number(b.connected) - Number(a.connected) || b.bars - a.bars)
        .slice(0, Tokens.installerWifiRowsShown)
    readonly property bool online: InstallerWifi.connected !== ""
    property string asking: ""

    function pick(network: var): void {
        if (network.connected || InstallerWifi.joining !== "" || network.ssid === asking)
            return
        InstallerWifi.forgetFailure()
        if (network.secure) {
            asking = network.ssid
            return
        }
        asking = ""
        InstallerWifi.join(network.ssid, "")
    }
    function join(password: string): void {
        if (asking === "" || password === "")
            return
        InstallerWifi.join(asking, password)
    }
    signal passwordCleared()

    function subOf(network: var): string {
        return network.connected ? InstallerWords.wifi.connected
             : InstallerWifi.joining === network.ssid ? InstallerWords.wifi.joining
             : network.secure ? InstallerWords.wifi.secured
             : InstallerWords.wifi.open
    }

    title: InstallerWords.wifi.title
    line: InstallerWords.wifi.line
    nextText: online ? InstallerWords.next : InstallerWords.skip
    nextPrimary: online
    first: networks.length > 0 ? rows : null
    onProceeded: flow.next()

    Binding {
        target: InstallerWifi
        property: "watching"
        value: true
    }
    Connections {
        target: InstallerWifi
        function onJoinChanged(): void {
            if (InstallerWifi.joining !== "")
                return
            page.passwordCleared()
            if (InstallerWifi.failed === "")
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
                visible: !InstallerWifi.listed
                spinning: visible
            }
            Txt {
                role: "sub"
                text: InstallerWifi.listed ? InstallerWords.wifi.none : InstallerWords.wifi.looking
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
                                            error: InstallerWifi.failed !== ""
                                            onVisibleChanged: if (visible) Qt.callLater(passwordField.focusField)
                                            Connections {
                                                target: page
                                                function onPasswordCleared(): void {
                                                    passwordField.text = ""
                                                }
                                            }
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
                                            kind: InstallerWifi.joining === "" ? "primary" : "plain"
                                            text: InstallerWifi.joining === "" ? InstallerWords.wifi.join : InstallerWords.wifi.stop
                                            enabled: passwordField.text !== "" || InstallerWifi.joining !== ""
                                            onClicked: InstallerWifi.joining === "" ? page.join(passwordField.text) : InstallerWifi.cancelJoin()
                                        }
                                    }
                                    Txt {
                                        width: parent.width
                                        visible: InstallerWifi.failed !== ""
                                        role: "danger"
                                        wrapMode: Text.Wrap
                                        text: InstallerWords.wifi[InstallerWifi.failed] ?? InstallerWords.wifi.join_failed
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
