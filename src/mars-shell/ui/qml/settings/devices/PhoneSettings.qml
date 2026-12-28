pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: settings

    required property PhonesPage page
    required property var device
    readonly property string name: device.name ?? ""
    readonly property bool connected: (device.link ?? "") !== ""
    readonly property bool ringing: device.ring === "ringing"
    readonly property int nameMost: 64

    function statusLine(): string {
        if (ringing)
            return "Ringing…"
        if (connected)
            return Format.connectedBy(device.link)
        if (device.look === "looking")
            return "Looking for it…"
        if (device.look === "not_found")
            return "Not found. Check that it’s on and near this laptop."
        return Format.lastSeen(device.seen)
    }
    function rename(name: string): var {
        page.rename(device.key, name.trim())
        return null
    }
    function askRemove(): void {
        const key = device.key
        page.pageMenu.confirm(removeRow, "Remove", `Remove ${name}? To use it with this laptop again, you’ll have to pair it again.`,
                              () => settings.page.run("link.forget", { key: key }, null))
    }

    InlineEdit {
        id: nameEdit
        slot: nameSlot
        textAlign: 0
        textSize: Tokens.headline
        maxLength: settings.nameMost
        commit: text => settings.rename(text)
    }
    Connections {
        target: settings.page
        function onLeavingDevice(): void { nameEdit.save(true) }
        function onRenamed(key: string, failure: string): void {
            if (key === settings.device.key)
                nameEdit.resolve(failure)
        }
    }

    Item {
        width: parent.width
        height: words.height + Tokens.headerAbove + Tokens.headerBelow

        Column {
            id: words
            x: Tokens.rowInset
            y: Tokens.headerAbove
            width: parent.width - 2 * x - (ringButton.visible ? ringButton.width + Tokens.gap : 0)

            Item {
                width: parent.width
                height: Tokens.iconButton
                Txt {
                    id: title
                    objectName: "link.name"
                    visible: !nameEdit.editing
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.min(implicitWidth, parent.width - pencil.width - Tokens.controlGap)
                    elide: Text.ElideRight
                    role: "headline"
                    text: settings.name
                }
                GlyphButton {
                    id: pencil
                    objectName: "link.rename"
                    visible: !nameEdit.editing
                    x: title.width + Tokens.controlGap
                    bare: true
                    glyph: Tokens.glyphPencil
                    glyphSize: Tokens.body
                    tip: "Rename"
                    onClicked: nameEdit.begin(settings.name)
                }
                Item {
                    id: nameSlot
                    anchors.fill: parent
                }
            }
            Txt {
                width: parent.width
                role: "sub"
                elide: Text.ElideRight
                text: settings.statusLine()
            }
        }
        Button {
            id: ringButton
            objectName: "link.ring"
            visible: (settings.device.ring ?? "") !== ""
            x: parent.width - width - Tokens.rowInset
            anchors.verticalCenter: words.verticalCenter
            kind: settings.ringing ? "primary" : "plain"
            filled: true
            rounded: true
            glyph: Tokens.glyphBellRing
            text: settings.ringing ? "Stop ringing" : settings.device.tablet ? "Ring tablet" : "Ring phone"
            onClicked: settings.page.run("link.ring", { key: settings.device.key, on: !settings.ringing }, null)
        }
    }
    SettingsGroup {
        SettingsRow {
            readonly property bool shows: !!settings.device.notifications
            lead: Tokens.glyphBell
            title: "Show its notifications"
            sub: shows ? "They appear here, and you can reply" : "They stay on the device"
            trail: Component {
                Switch {
                    checked: !!settings.device.notifications
                    act: (on, done) => settings.page.run("link.notifications", { key: settings.device.key, on: on }, done)
                }
            }
        }
        SettingsRow {
            readonly property bool opens: !!settings.device.opens_links
            lead: Tokens.glyphLink
            title: "Open shared links"
            sub: opens ? "Links it shares open in your browser" : "You get a notification first"
            trail: Component {
                Switch {
                    checked: !!settings.device.opens_links
                    act: (on, done) => settings.page.run("link.open_links", { key: settings.device.key, on: on }, done)
                }
            }
        }
        SettingsRow {
            id: removeRow
            objectName: "link.remove"
            lead: Tokens.glyphDelete
            title: "Remove…"
            destructive: true
            clickable: true
            onClicked: settings.askRemove()
        }
    }
}
