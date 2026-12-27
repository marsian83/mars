pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: defaults

    required property AppsFacts facts
    required property AppsChanges changes
    required property var app
    readonly property var roles: facts.rolesFor(app)

    width: parent ? parent.width : implicitWidth
    visible: roles.length > 0

    Header { text: "Default for" }
    SettingsGroup {
        Repeater {
            model: defaults.roles.length
            SettingsRow {
                id: row
                required property int index
                readonly property var role: defaults.roles[index] ?? ({ role: "" })
                readonly property bool isDefault: pick.shown === true
                title: defaults.facts.roleNames[role.role] ?? ""
                sub: isDefault ? defaults.facts.elsewhereWords(role) : role.app ? `Now ${role.app.name}` : ""
                value: isDefault ? "Default" : ""
                check: isDefault
                busy: pick.holding
                trail: isDefault ? null : makeDefault

                Component {
                    id: makeDefault
                    Button {
                        objectName: `apps.default.${row.role.role}`
                        text: "Make Default"
                        filled: true
                        onClicked: pick.choose(true, (_, done) => defaults.changes.setRole(row.role.role, defaults.app.id, done))
                    }
                }
                HeldPick { id: pick; inEffect: row.role.app?.id === defaults.app.id }
            }
        }
    }
}
