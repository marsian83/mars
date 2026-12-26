pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: profiles

    required property bool trying
    required property var schemes
    required property Menu menu
    required property var runFor
    readonly property bool viewing: visible && pages?.current === name
    readonly property bool preparingTrial: action.runsFor("theme.profile_try")
    readonly property int nameLimit: 48
    readonly property string proposed: nameField.text.trim()
    readonly property bool taken: entries.some(entry => entry.name === proposed)
    readonly property bool canSave: listed && !trying && !action.running && proposed !== "" && !taken
    property var entries: []
    property bool listed: false
    property string notice
    property string workingOn

    name: "profiles"
    title: "Profiles"

    InFlight { id: action }
    Pending { id: profilePending; active: action.running }

    onViewingChanged: if (viewing) {
        notice = ""
        refresh()
    }

    function refresh(): void {
        if (action.running)
            return
        action.run("theme.profiles", done => runFor("theme.profiles", "theme.profiles", {}, (ok, reply) => {
            done(ok, reply)
            profiles.listed = ok
            profiles.entries = ok ? reply.profiles ?? [] : []
        }))
    }
    function request(verb: string, profileName: string): void {
        if (action.running)
            return
        notice = ""
        workingOn = profileName
        const args = profileName === "" ? {} : { name: profileName }
        action.run(verb, done => runFor("theme.profiles", verb, args, (ok, reply) => {
            done(ok, reply)
            profiles.workingOn = ""
            if (ok)
                profiles.succeeded(verb, reply)
        }))
    }
    function succeeded(verb: string, reply: var): void {
        if (verb === "theme.profile_try") {
            if (viewing)
                pages.stepBack()
        } else if (verb === "theme.profile_export") {
            notice = `Exported to ${reply.path}`
        } else if (verb !== "theme.profile_import" || reply.name) {
            if (verb === "theme.profile_save")
                nameField.clear()
            if (reply.name)
                notice = `Imported “${reply.name}”`
            refresh()
        }
    }
    function more(button: Item, profileName: string): void {
        menu.under(button, [
            ["Export to Downloads", () => profiles.request("theme.profile_export", profileName)],
            ["Delete…", [`Delete “${profileName}”? Your current look will stay the same.`,
                         [["Delete", () => profiles.request("theme.profile_delete", profileName), "danger"]]], "danger"]
        ], "")
    }
    function details(entry: var): string {
        const scheme = schemes.find(s => s.id === entry.scheme)
        const accent = scheme?.accents?.find(dot => dot.role === entry.accent)?.name ?? entry.accent?.replace("_", " ")
        return [scheme?.name ?? entry.scheme, accent, entry.wallpaper ? "Wallpaper" : ""].filter(part => !!part).join(" · ")
    }

    Header {
        text: "Save current look"
        first: true
        busy: profilePending.shown && action.runsFor("theme.profile_save")
    }
    PageNote {
        text: profiles.trying ? "Save or cancel the current changes before saving or trying a profile."
              : "Keep your colour scheme, accent, wallpaper and effects, fonts, text size and pointer together."
    }
    Gap { wide: false }
    SettingsGroup {
        Item {
            width: parent.width
            height: Math.max(nameField.height, saveButton.height) + 2 * Tokens.settingsCardPad
            Field {
                id: nameField
                objectName: "settings.theme.profileName"
                anchors.verticalCenter: parent.verticalCenter
                x: Tokens.settingsCardPad
                width: saveButton.x - x - Tokens.controlGap
                placeholder: "Profile name"
                maxLength: profiles.nameLimit
                enabled: !profiles.trying && !action.running
                error: profiles.taken
                onAccepted: if (profiles.canSave) profiles.request("theme.profile_save", profiles.proposed)
            }
            Button {
                id: saveButton
                anchors.right: parent.right
                anchors.rightMargin: Tokens.settingsCardPad
                anchors.verticalCenter: parent.verticalCenter
                text: "Save profile"
                kind: "primary"
                enabled: profiles.canSave
                onClicked: profiles.request("theme.profile_save", profiles.proposed)
            }
        }
    }
    PageNote {
        visible: profiles.taken
        topPadding: Tokens.pad
        text: "A profile with that name already exists. Choose another name."
    }

    Header {
        text: "Saved profiles"
        trail: Component {
            ProgressButton {
                label: "Import…"
                busy: profilePending.shown && action.runsFor("theme.profile_import")
                enabled: !action.running
                onClicked: profiles.request("theme.profile_import", "")
            }
        }
    }
    PageNote {
        text: "Exports include the wallpaper. Fonts and pointer themes need to be installed separately on the other computer."
    }
    PageNote {
        visible: profiles.notice !== ""
        topPadding: Tokens.pad
        text: profiles.notice
        wrapMode: Text.WrapAnywhere
    }
    Gap { wide: false }
    SettingsGroup {
        visible: profiles.entries.length > 0
        Repeater {
            model: profiles.entries.length
            SettingsRow {
                id: row
                required property int index
                readonly property var entry: profiles.entries[index] ?? ({})
                title: entry.name ?? ""
                sub: profiles.details(entry)
                busy: profilePending.shown && profiles.workingOn === title
                trail: Component {
                    Row {
                        spacing: Tokens.controlGap
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Try"
                            filled: true
                            Accessible.name: `Try ${row.title}`
                            enabled: !profiles.trying && !action.running
                            onClicked: profiles.request("theme.profile_try", row.title)
                        }
                        Button {
                            id: moreButton
                            anchors.verticalCenter: parent.verticalCenter
                            kind: "icon"
                            glyph: Tokens.glyphMore
                            enabled: !action.running
                            tip: `Export or delete ${row.title}`
                            onClicked: profiles.more(moreButton, row.title)
                        }
                    }
                }
            }
        }
    }
    PageNote {
        visible: profiles.listed && profiles.entries.length === 0
        text: "No profiles yet. Save your current look or import one from a file."
    }
    PageNote {
        visible: profilePending.shown && action.runsFor("theme.profiles")
        text: "Loading profiles…"
    }
    Button {
        x: Tokens.pad
        visible: !profiles.listed && !action.running
        text: "Try again"
        filled: true
        onClicked: profiles.refresh()
    }
}
