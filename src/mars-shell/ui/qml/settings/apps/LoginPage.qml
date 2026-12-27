pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: login

    required property AppsFacts facts
    required property AppsChanges changes

    name: "login"
    title: "Open at login"

    Item {
        AddStartupAppDialog { id: addDialog }
    }
    PageNote { text: "Changes start at your next login." }
    Gap {}
    SettingsGroup {
        Repeater {
            model: login.facts.entries.length
            SettingsRow {
                id: entryRow
                required property int index
                readonly property var entry: login.facts.entries[index] ?? ({ id: "", name: "", on: false, installed: true, removable: false })
                title: entry.name
                lead: Tokens.glyphApps
                leadSize: Tokens.appRowIcon
                iconNames: entry.icon ? [entry.icon] : null
                sub: entry.installed ? "" : "Not installed"
                trail: Component {
                    Row {
                        spacing: Tokens.controlGap
                        Button {
                            visible: entryRow.entry.removable
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Remove"
                            filled: true
                            onClicked: login.changes.removeEntry(entryRow.entry.id)
                        }
                        Switch {
                            visible: entryRow.entry.installed
                            anchors.verticalCenter: parent.verticalCenter
                            checked: entryRow.entry.on
                            act: (on, done) => login.changes.setEntry(entryRow.entry.id, on, done)
                        }
                    }
                }
            }
        }
        SettingsRow {
            title: login.facts.entries.length > 0 || !login.facts.loginKnown ? "Open another app" : "No apps open at login"
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            trail: Component {
                Button {
                    text: "Add App…"
                    filled: true
                    onClicked: addDialog.begin()
                }
            }
        }
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Mars services"
            value: "Activity"
            lead: Tokens.glyphActivity
            chevron: true
            clickable: true
            onClicked: login.changes.openPage("activity", "")
        }
    }
}
