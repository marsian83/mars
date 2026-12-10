pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var disk: flow.disks.find(entry => entry.id === flow.diskId) ?? null
    readonly property var zoneEntry: Catalog.zones.find(entry => entry.id === flow.zone) ?? null
    readonly property var rows: [
        { step: "disk", glyph: Tokens.glyphLocked, label: InstallerWords.review.disk, value: diskWords(), locked: true },
        { step: "keyboard", glyph: Tokens.glyphKeyboard, label: InstallerWords.review.keyboard, value: flow.keyboard?.name ?? "" },
        { step: "account", glyph: Tokens.glyphAccounts, label: InstallerWords.review.account, value: InstallerWords.review.account_(flow.fullName.trim(), flow.userName) },
        { step: "passphrase", glyph: Tokens.glyphKey, label: InstallerWords.review.passphrase,
          value: flow.samePass ? InstallerWords.review.samePass : InstallerWords.review.ownPass, hidden: !flow.encrypt },
        { step: "wifi", glyph: Tokens.glyphWifi, label: InstallerWords.review.wifi, value: Wifi.connected !== "" ? Wifi.connected : InstallerWords.review.offline },
        { step: "zone", glyph: Tokens.glyphClock, label: InstallerWords.review.zone,
          value: zoneEntry ? `${zoneEntry.city} (${Zones.offsetOf(zoneEntry.id, Clock.minute)})` : "" },
        { step: "copilot", glyph: Tokens.glyphMic, label: InstallerWords.review.copilot,
          value: !flow.copilotKey ? InstallerWords.review.skipped : flow.copilotMode === "dictation" ? InstallerWords.review.copilotDictation : InstallerWords.review.copilotCtrl },
        { step: "look", glyph: Tokens.glyphPalette, label: InstallerWords.review.look, value: flow.theme?.name ?? "" }
    ].filter(row => !row.hidden)
    property string problem: ""

    function diskWords(): string {
        const words = flow.option.startsWith("shrink:")
            ? InstallerWords.review.beside(InstallerCodeWords.contentsName((disk?.partitions ?? []).find(part => `shrink:${part.number}` === flow.option) ?? null),
                                  Format.bytes(flow.marsBytes))
            : flow.option.startsWith("free:") ? InstallerWords.review.free(Format.bytes(flow.marsBytes))
            : InstallerWords.review.whole
        return flow.encrypt ? words : `${words}, ${InstallerWords.review.unencrypted}`
    }

    title: InstallerWords.review.title
    line: InstallerWords.review.line
    nextText: InstallerWords.review.install
    onProceeded: {
        busy = true
        problem = ""
        Engine.send("finish", {}, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.forward()
        })
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        Group {
            width: parent.width

            RowGroup {
                width: parent.width
                height: column.implicitHeight
                Accessible.name: InstallerWords.review.list

                Column {
                    id: column
                    width: parent.width

                    Repeater {
                        model: page.rows

                        PickRow {
                            required property var modelData
                            glyphLead: true
                            lead: ({ glyph: modelData.glyph })
                            title: modelData.label
                            caption: modelData.value
                            Accessible.role: modelData.locked ? Accessible.StaticText : Accessible.Button
                            Accessible.name: `${modelData.label}: ${modelData.value}`
                            Accessible.description: modelData.locked ? InstallerWords.review.diskLocked : ""
                            onClicked: if (!modelData.locked) page.flow.go(modelData.step)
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
