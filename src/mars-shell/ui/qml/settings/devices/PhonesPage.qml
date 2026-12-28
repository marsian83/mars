pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var link: linkTopic.data
    readonly property int tabletShortSide: 600
    readonly property bool known: link.present !== undefined
    readonly property bool present: !!link.present
    readonly property var drawn: (arrangementTopic.data.paired ?? []).concat(arrangementTopic.data.devices ?? [])
    readonly property var devices: (link.devices ?? []).map(device => pictured(device))
    readonly property bool listed: present && !!link.devices
    readonly property var keys: (link.devices ?? []).map(device => device.key)
    readonly property var chosen: devices.find(device => device.key === picked) ?? null
    readonly property bool anyAway: devices.some(device => device.link === "")
    readonly property bool looking: devices.some(device => device.look === "looking")
    readonly property var preferences: link.preferences ?? null
    readonly property alias pageMenu: menu
    property string picked
    property var keysBefore: []

    function pictured(device: var): var {
        const looks = drawn.find(entry => entry.id === device.key)
        const screen = looks?.screen ?? null
        return Object.assign({}, device, {
            status: device.ring === "ringing" ? "Ringing" : device.link !== "" ? Format.linkWay(device.link) : Format.lookWords(device.look) || "Not nearby",
            tablet: screen !== null && Math.min(screen.width, screen.height) >= tabletShortSide,
            screen: screen,
            face: looks?.face ?? null
        })
    }
    function pick(key: string): void {
        if (key === picked)
            return
        leavingDevice()
        picked = key
    }
    function rename(key: string, name: string): void {
        page.run("link.rename", { key: key, name: name }, (ok, reply) => page.renamed(key, ok ? "" : Format.failure(reply)))
    }
    function followKeys(): void {
        if (!listed)
            return
        const added = keysBefore.length > 0 ? keys.find(key => !keysBefore.includes(key)) : undefined
        if (added !== undefined)
            pick(added)
        else if (!keys.includes(picked))
            pick(keys[0] ?? "")
        keysBefore = keys
    }
    signal leavingDevice()
    signal renamed(string key, string failure)

    onKeysChanged: followKeys()
    onListedChanged: followKeys()
    onVisibleChanged: if (!visible) stage.leave()

    Topic { id: linkTopic; name: "link" }
    Topic { id: arrangementTopic; name: "arrangement" }
    Topic { id: wifiTopic; name: "wifi" }

    titleTrail: Button {
        objectName: "link.rescan"
        visible: page.present && page.anyAway && !stage.pairing
        enabled: !page.looking
        filled: true
        rounded: true
        glyph: Tokens.glyphRefresh
        text: page.looking ? "Scanning…" : "Rescan nearby devices"
        onClicked: page.run("link.look", {}, null)
    }
    head: PhonesStage {
        id: stage
        page: page
        width: parent.width
        visible: page.present
    }
    aside: Menu { id: menu }

    listShown: page.known

    EmptyState {
        visible: !page.present
        glyph: Tokens.glyphPhones
        text: "Mars Link isn’t running, so phones and tablets can’t connect."
    }
    Repeater {
        model: page.picked === "" ? [] : [page.picked]
        PhoneSettings {
            page: page
            width: parent?.width ?? 0
            visible: page.present && page.chosen !== null && !stage.pairing
            device: page.chosen ?? ({})
        }
    }
    AllPhonesGroup {
        page: page
        width: parent.width
        visible: page.present && page.preferences !== null
        preferences: page.preferences ?? ({})
        group: page.link.group ?? ({})
        canHost: !!wifiTopic.data.can_host
    }
}
