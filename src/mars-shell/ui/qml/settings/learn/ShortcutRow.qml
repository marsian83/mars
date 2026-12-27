pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: shortcut

    required property var modelData
    property var binding: modelData
    readonly property string firstDefault: ((binding.defaults ?? [])[0] ?? []).join("+")

    title: binding.description
    clickable: true
    takesKeys: true
    spokenTrail: Array.from(binding.combos, combo => Array.from(combo).join(" ")).join(", ")
    chevron: true
    value: binding.state === "off" ? "Off" : binding.state === "changed" ? "Changed" : ""
    sub: binding.state === "taken" ? `${firstDefault} is used by ${binding.taken_by}` : ""

    trail: Component {
        KeyCombos {
            combos: shortcut.binding.combos
        }
    }
}
