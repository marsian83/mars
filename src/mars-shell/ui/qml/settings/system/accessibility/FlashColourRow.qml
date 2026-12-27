pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string colour
    required property var act
    readonly property var names: ({ yellow: "Yellow", white: "White", orange: "Orange", green: "Green", blue: "Blue", pink: "Pink" })

    function pick(name: string): void {
        if (!held.choose(name, (asked, done) => row.act({ flash_colour: asked }, done)))
            row.act({ flash_colour: name }, null)
    }

    nested: true
    title: "Colour"
    sub: names[held.shown] ?? ""
    HeldPick { id: held; inEffect: row.colour }
    trail: Component {
        Row {
            spacing: Tokens.controlGap
            Repeater {
                model: Object.keys(row.names)
                Swatch {
                    required property string modelData
                    colour: Tokens.screenFlashColours[modelData]
                    chosen: modelData === held.shown
                    busy: held.holds(modelData)
                    tip: row.names[modelData]
                    onPicked: row.pick(modelData)
                }
            }
        }
    }
}
