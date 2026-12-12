pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var plan: flow.plan
    readonly property var values: flow.values
    readonly property var keyboardEntry: values.keyboard ? Catalog.keyboards.find(entry => entry.layout === values.keyboard.layout && entry.variant === (values.keyboard.variant ?? "")) ?? null : null
    readonly property var zoneEntry: Catalog.zones.find(entry => entry.id === values.zone) ?? null
    readonly property var themeEntry: flow.themes.find(entry => entry.id === values.theme) ?? null
    readonly property var rows: [
        { step: "disk", glyph: Tokens.glyphLocked, label: InstallerWords.review.disk, value: diskWords(), locked: true },
        { step: "keyboard", glyph: Tokens.glyphKeyboard, label: InstallerWords.review.keyboard, kinds: ["keyboard"],
          value: keyboardEntry?.name ?? values.keyboard?.layout ?? "" },
        { step: "account", glyph: Tokens.glyphAccounts, label: InstallerWords.review.account, kinds: ["user", "hostname"],
          value: values.user ? InstallerWords.review.account_(values.user.full_name ?? "", values.user.name) : "" },
        { step: "passphrase", glyph: Tokens.glyphKey, label: InstallerWords.review.passphrase, kinds: ["disk_passphrase"],
          value: flow.state.passphrase_same_as_login ? InstallerWords.review.samePass : InstallerWords.review.ownPass, hidden: !flow.encrypting },
        { step: "wifi", glyph: Tokens.glyphWifi, label: InstallerWords.review.wifi, kinds: ["wifi"],
          value: values.wifi_ssid ?? InstallerWords.review.offline, hidden: !InstallerWifi.present },
        { step: "zone", glyph: Tokens.glyphClock, label: InstallerWords.review.zone, kinds: ["timezone"],
          value: zoneEntry ? `${zoneEntry.city} (${Zones.offsetOf(zoneEntry.id, Clock.minute)})` : values.zone ?? "" },
        { step: "copilot", glyph: Tokens.glyphMic, label: InstallerWords.review.copilot, kinds: ["copilot_key"],
          value: InstallerWords.review.copilotChoices[values.copilot] ?? "" },
        { step: "look", glyph: Tokens.glyphPalette, label: InstallerWords.review.look, kinds: ["theme"],
          value: themeEntry?.name ?? values.theme ?? "", hidden: flow.themes.length === 0 }
    ].filter(row => !row.hidden)

    function diskWords(): string {
        if (!plan)
            return ""
        const marsBytes = Format.bytes(flow.plannedMarsBytes)
        const words = flow.plannedShrink ? InstallerWords.review.beside(flow.shrunkName, marsBytes)
            : plan.beside ? InstallerWords.review.free(marsBytes)
            : InstallerWords.review.whole
        return plan.encrypt ? words : `${words}, ${InstallerWords.review.unencrypted}`
    }
    function answered(row: var): string {
        const statuses = (row.kinds ?? []).map(kind => page.flow.state.answers?.[kind] ?? null)
        const refused = statuses.find(status => status?.state === "invalid")
        if (refused)
            return InstallerCodeWords.problemWords(refused.problems ?? [])
        if (statuses.some(status => status?.state === "checking"))
            return InstallerWords.review.checking
        if (statuses.some(status => status?.state !== "valid"))
            return InstallerWords.review.missing
        return row.value
    }

    title: InstallerWords.review.title
    line: InstallerWords.review.line
    nextText: InstallerWords.review.install
    onProceeded: flow.request(step, "finish", {}, "finish")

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
                            readonly property string shown: page.answered(modelData)
                            glyphLead: true
                            lead: ({ glyph: modelData.glyph })
                            title: modelData.label
                            caption: shown
                            Accessible.role: modelData.locked ? Accessible.StaticText : Accessible.Button
                            Accessible.name: `${modelData.label}: ${shown}`
                            Accessible.description: modelData.locked ? InstallerWords.review.diskLocked : ""
                            onClicked: if (!modelData.locked) page.flow.leaveTo(modelData.step)
                        }
                    }
                }
            }
        }
        Txt {
            width: parent.width
            visible: page.flow.secureBoot
            role: "strong"
            wrapMode: Text.Wrap
            text: InstallerWords.review.secureBoot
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
