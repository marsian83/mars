pragma ComponentBehavior: Bound
import QtQuick

WifiAddressPage {
    id: page
    name: "dns"
    title: "Configure DNS"
    verb: "wifi.configure_dns"
    saved: panel.netSettings.dns ?? ({})
    readonly property int most: saved.max ?? 0
    readonly property bool canAdd: most > 0 && servers.length < most
    property var servers: []
    readonly property string typed: adder.editing ? adder.field.text.trim() : ""
    readonly property var wanted: typed !== "" && refusal(typed) === "" ? servers.concat([typed]) : servers
    filled: !manual || wanted.length > 0
    changed: manual !== !!saved.manual || (manual && wanted.join(" ") !== (saved.servers ?? []).join(" "))

    function refusal(server: string): string {
        if (servers.indexOf(server) >= 0)
            return `${server} is already in the list.`
        if (servers.length >= most)
            return `Up to ${Format.count(most, "server", "servers")}.`
        return ""
    }
    function add(text: string): string {
        const server = text.trim()
        if (server === "")
            return ""
        const why = refusal(server)
        if (why === "") {
            edit()
            servers = servers.concat([server])
        }
        return why
    }
    function remove(server: string): void {
        edit()
        servers = servers.filter(kept => kept !== server)
    }

    onDrafted: {
        const live = panel.detailJoined && panel.link.live ? panel.link.live.servers ?? [] : []
        servers = Array.from(saved.manual ? saved.servers ?? [] : live).slice(0, most)
    }
    onEntered: adder.cancel()
    onPicked: wantsManual => {
        if (!wantsManual)
            adder.cancel()
    }
    onSaveAsked: {
        const list = wanted
        adder.cancel()
        servers = list
        send({ servers: list })
    }

    Header { text: "DNS Servers" }
    Group {
        width: parent.width
        Repeater {
            model: page.servers
            SettingsRow {
                id: server
                required property string modelData
                objectName: "wifi.dns.server." + modelData
                title: modelData
                titleElide: Text.ElideMiddle
                trail: Component {
                    RowButton {
                        objectName: "wifi.dns.remove." + server.modelData
                        danger: true
                        glyph: Tokens.glyphRemove
                        tip: "Remove"
                        onClicked: page.remove(server.modelData)
                    }
                }
            }
        }
        SettingsRow {
            id: addRow
            objectName: "wifi.dns.add"
            visible: page.canAdd
            title: "Add Server"
            titleColor: Theme.accent
            clickable: !editing
            onClicked: adder.begin("")
        }
    }

    InlineEdit {
        id: adder
        row: addRow
        staysOpen: page.canAdd
        commit: text => page.add(text)
        onFailed: why => page.message = why
        onEdited: page.edit()
    }
}
