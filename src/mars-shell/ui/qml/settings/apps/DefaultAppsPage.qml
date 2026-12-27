pragma ComponentBehavior: Bound
import QtQuick

SettingsSubpage {
    id: defaults

    required property AppsFacts facts
    required property AppsChanges changes
    required property Menu menu

    name: "defaults"
    title: "Default apps"

    SettingsGroup {
        visible: defaults.facts.roles.length > 0
        Repeater {
            model: defaults.facts.roles.length
            DefaultAppRow {
                id: row
                required property int index
                role: defaults.facts.roles[index] ?? ({ role: "" })
                title: defaults.facts.roleNames[role.role] ?? ""
                kind: defaults.facts.kindsOf[role.role] ?? "files"
                mixedWords: defaults.facts.elsewhereWords(role)
                pickMenu: defaults.menu
                act: (app, done) => defaults.changes.setRole(row.role.role, app, done)
            }
        }
    }
    EmptyState {
        visible: defaults.facts.known && !defaults.facts.defaultsKnown
        text: "Your default apps couldn’t be read."
    }
}
