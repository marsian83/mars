pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property Vpn panel
    name: "main"

    Column {
        width: parent.width
        Group {
            width: parent.width
            SettingsRow {
                size: "tall"
                title: "VPN"
                titleStrong: true
                lead: page.panel.busy === "" ? Tokens.glyphVpnOff : page.panel.connecting ? Tokens.glyphWaiting : (page.panel.s.badge ?? Tokens.glyphVpnOff)
                leadClass: page.panel.busy === null && page.panel.s.badge_on ? "badge on"
                         : page.panel.busy === null && page.panel.s.badge_alert ? "badge alert" : "badge"
                sub: page.panel.error !== "" ? page.panel.error : page.panel.connecting ? "Connecting…" : page.panel.busy === "" ? "Disconnecting…" : (page.panel.s.line ?? "")
                subNum: true
                subTone: page.panel.error !== "" || (page.panel.busy === null && !!page.panel.s.line_error) ? "danger" : ""
                tip: page.panel.error !== "" ? page.panel.error : (page.panel.s.line_tip ?? "")
                trail: Component {
                    Switch {
                        objectName: "vpn.power"
                        checked: (!!page.panel.s.power || page.panel.connecting) && page.panel.busy !== ""
                        enabled: page.panel.busy === null && !!page.panel.s.power_sensitive
                        act: (on, done) => page.panel.power(on, done)
                    }
                }
            }
            SettingsRow { title: "Location"; value: page.panel.busy !== null ? "—" : (page.panel.s.location ?? "") }
            SettingsRow {
                id: ipRow
                readonly property string ip: page.panel.busy !== null ? "" : (page.panel.s.ip ?? "")
                title: "IP Address"
                value: page.panel.busy !== null ? "—" : ip
                valueNum: true
                trail: ipRow.ip !== "" ? copyIp : null
                Component {
                    id: copyIp
                    CopyButton {
                        objectName: "vpn.ip.copy"
                        bare: true
                        text: ipRow.ip
                    }
                }
            }
        }
        Header { text: "Server" }
        Group {
            width: parent.width
            SettingsRow {
                objectName: "vpn.server"
                title: page.panel.s.server ? page.panel.s.server.title : ""
                lead: page.panel.s.server ? page.panel.s.server.glyph : Tokens.glyphEarth
                leadClass: "flag"
                value: page.panel.s.server ? page.panel.s.server.value : ""
                chevron: true
                clickable: true
                onClicked: page.pages.enter("places")
            }
        }
        Header { text: "Options" }
        Group {
            width: parent.width
            SettingsRow {
                title: "Kill Switch"
                trail: Component {
                    Switch {
                        objectName: "vpn.killswitch"
                        checked: page.panel.ksBusy ? page.panel.ksWant : !!page.panel.s.killswitch
                        enabled: !page.panel.ksBusy
                        act: (on, done) => page.panel.killswitch(on, done)
                    }
                }
            }
            SettingsRow {
                title: "Local Network"
                tip: "Local addresses skip the VPN, including other networks behind your router"
                trail: Component {
                    Switch {
                        objectName: "vpn.lan"
                        checked: !!page.panel.s.lan
                        act: (on, done) => Core.call("vpn.lan", { on: on }, page.panel.reply("lan", done))
                    }
                }
            }
            SettingsRow {
                objectName: "vpn.row.auto"
                title: "Auto-Connect"
                value: page.panel.s.auto_row ?? ""
                chevron: true
                clickable: true
                onClicked: page.pages.enter("auto-connect")
            }
            SettingsRow {
                objectName: "vpn.row.servers"
                title: "Manage Servers"
                value: page.panel.s.manage ?? ""
                chevron: true
                clickable: true
                onClicked: page.pages.enter("servers")
            }
        }
    }
}
