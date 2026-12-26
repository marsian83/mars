pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: accents

    required property var offered
    required property HeldPick pick
    signal picked(string role)

    component AccentSwatch: Swatch {
        required property string role
        chosen: role === accents.pick.shown
        busy: accents.pick.holds(role)
        Accessible.role: Accessible.RadioButton
        Accessible.name: text || tip
        Accessible.checkable: true
        Accessible.checked: chosen
        Accessible.onPressAction: picked()
        onPicked: accents.picked(role)
    }

    SettingsRow {
        id: row
        title: "Accent"
        size: "tall"
        fitsTrail: true
        trail: Component {
            Row {
                spacing: Tokens.controlGap
                AccentSwatch {
                    id: own
                    anchors.verticalCenter: parent.verticalCenter
                    role: ""
                    text: "Scheme's own"
                }
                Grid {
                    readonly property int across: Math.max(1, Math.floor((row.trailRoom - own.width) / (Tokens.swatch + spacing)))
                    readonly property int lines: Math.max(1, Math.ceil(dots.count / across))
                    columns: Math.max(1, Math.ceil(dots.count / lines))
                    spacing: Tokens.controlGap
                    Repeater {
                        id: dots
                        model: accents.offered
                        AccentSwatch {
                            required property var modelData
                            role: modelData.role
                            colour: modelData.colour
                            tip: modelData.name
                        }
                    }
                }
            }
        }
    }
}
