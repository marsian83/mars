pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var firewall: firewallTopic.data
    readonly property string unavailable: firewall.unavailable ?? ""
    readonly property bool listed: firewall.read === true && unavailable === ""
    readonly property bool turnedOn: listed && firewall.on === true
    readonly property var networks: firewall.networks ?? []
    readonly property var joined: networks.filter(network => network.current)
    readonly property var others: networks.filter(network => !network.current)
    readonly property list<string> joinedKeys: joined.map((network, at) => network.id || String(at))

    onJoinedKeysChanged: joinedOrder.follow(joinedKeys)
    Component.onCompleted: joinedOrder.follow(joinedKeys)
    listShown: firewall.read === true

    Topic { id: firewallTopic; name: "firewall" }
    KeyOrder { id: joinedOrder }

    aside: AllowPortDialog {
        id: portDialog
        objectName: "firewall.allowPort"
        page: page
    }
    subpages: OtherNetworksPage {
        page: page
        networks: page.others
    }

    SettingsGroup {
        SwitchRow {
            objectName: "firewall.on"
            key: "on"
            title: "Firewall"
            sub: page.unavailable !== "" ? page.unavailable : "Other devices can only reach apps you allow"
            subError: page.unavailable !== ""
            enabled: page.listed
            values: page.firewall
            act: (change, done) => page.run("firewall.set", change, done)
        }
        SettingsRow {
            visible: page.turnedOn && page.firewall.blocked === true
            title: "Everything is blocked"
            sub: "No device can reach the apps below, even where they’re on"
            trail: Component {
                Button {
                    objectName: "firewall.unblock"
                    text: "Unblock"
                    filled: true
                    enabled: !unblocking.running
                    onClicked: unblocking.run("", done => page.run("firewall.set", { blocked: false }, done))
                    InFlight { id: unblocking }
                }
            }
        }
    }
    Footer {
        visible: page.listed && !page.turnedOn
        tone: "danger"
        text: "Any device on your network can reach every app on this computer."
    }

    Header { text: "This network"; visible: page.turnedOn }
    PageNote {
        visible: page.turnedOn && page.joined.length === 0
        bottomPadding: Tokens.pad
        text: "You’re not on a network."
    }
    SettingsGroup {
        visible: page.turnedOn && page.networks.length > 0
        Repeater {
            model: joinedOrder
            SettingsRow {
                id: here
                required property string key
                required property int index
                readonly property var network: page.joined[here.index] ?? ({})
                objectName: "firewall.here"
                size: "tall"
                lead: network.wired ? Tokens.glyphEthernet : Tokens.glyphWifi
                title: network.title ?? ""
                sub: network.reach ?? ""
                below: network.always_public && network.about !== "" ? alwaysPublic : null
                trail: Component {
                    NetworkTrust {
                        page: page
                        network: here.network
                    }
                }
                Component {
                    id: alwaysPublic
                    RowNote { text: here.network.about }
                }
            }
        }
        SettingsRow {
            objectName: "firewall.others"
            visible: page.others.length > 0
            title: "Other networks"
            sub: "New ones start as public"
            chevron: true
            clickable: true
            onClicked: page.enter("networks")
        }
    }
    Footer {
        visible: page.turnedOn && page.joined.length > 0
        text: "Trust a network only if you know who else uses it. Auto-Connect VPN uses the same list."
    }

    ReachTable {
        visible: page.turnedOn
        page: page
        firewall: page.firewall
        onPortAsked: portDialog.ask()
        onTrusted: page.joined.some(network => network.trusted)
        onPublic: page.joined.some(network => !network.trusted)
    }
    ShutOutGroup {
        visible: page.turnedOn && keys.length > 0
        page: page
        programs: page.firewall.shut_out ?? []
    }
}
