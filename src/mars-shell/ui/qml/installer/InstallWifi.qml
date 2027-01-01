pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var networks: {
        const inRange = InstallerWifi.networks.slice().sort((a, b) => Number(b.connected) - Number(a.connected) || b.bars - a.bars)
        const strongest = inRange.slice(0, Tokens.installerWifiRowsShown)
        if (!picked || strongest.some(network => network.ssid === asking))
            return strongest
        const pickedNow = inRange.find(network => network.ssid === asking) ?? { ssid: asking, secure: picked.secure, bars: 0, connected: false }
        return strongest.slice(0, Tokens.installerWifiRowsShown - 1).concat(pickedNow)
    }
    readonly property list<string> ssids: networks.map(network => network.ssid)
    readonly property bool online: InstallerWifi.connected !== ""
    property var picked: null
    readonly property string asking: picked?.ssid ?? ""

    function pick(network: var): void {
        if (network.connected || InstallerWifi.joining !== "" || network.ssid === asking)
            return
        InstallerWifi.forgetFailure()
        if (network.secure) {
            picked = network
            return
        }
        picked = null
        InstallerWifi.join(network.ssid, "")
    }
    function stopAsking(row: Item): void {
        const ssid = asking
        row.forceActiveFocus()
        picked = null
        InstallerWifi.forgetFailure()
        if (!ssids.includes(ssid))
            rows.enter()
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
    onSsidsChanged: order.follow(ssids)
    Component.onCompleted: {
        order.follow(ssids)
        InstallerWifi.forgetFailure()
    }

    KeyOrder { id: order }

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
                page.picked = null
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
                        model: order

                        InstallChoiceLine {
                            id: row
                            required property string key
                            readonly property var network: page.networks.find(each => each.ssid === key) ?? ({ ssid: key, bars: 0, secure: false, connected: false })
                            readonly property bool asked: page.asking === network.ssid && !network.connected
                            title: network.ssid
                            sub: page.subOf(network)
                            glyph: Tokens.glyphWifiBars[network.bars] ?? Tokens.glyphWifi
                            chosen: network.connected
                            onClicked: page.pick(network)
                            onEntered: page.pick(network)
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
                                            placeholder: InstallerWords.wifi.passwordFor(row.network.ssid)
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
                                                    page.stopAsking(row)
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
                                    WifiFailure { width: parent.width }
                                }
                            ]
                        }
                    }
                }
            }
        }
        WifiFailure {
            objectName: "installer.wifi.failure"
            width: parent.width
            visible: InstallerWifi.failed !== "" && page.asking === ""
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
