pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: firmware

    required property Power panel
    required property real columnWidth

    width: parent.width
    visible: switches.count > 0

    Topic { id: topic; name: "power.firmware" }

    Divider { section: true }
    Repeater {
        id: switches
        model: topic.rows
        Item {
            id: sw
            required property var row
            required property int index
            readonly property int above: index ? Tokens.powerRowGap : 0
            width: firmware.columnWidth
            height: Math.max(swText.implicitHeight, toggle.height) + above
            Glyph {
                y: sw.above + (sw.height - sw.above - height) / 2
                width: Tokens.powerSwitchGlyph
                text: sw.row.glyph
            }
            Column {
                id: swText
                x: Tokens.powerSwitchGlyph + Tokens.powerRowGap
                y: sw.above + (sw.height - sw.above - height) / 2
                width: toggle.x - Tokens.powerRowGap - x
                Txt { role: "title"; text: sw.row.title }
                Txt { width: parent.width; role: "meta"; wrapMode: Text.Wrap; text: sw.row.sub }
            }
            Switch {
                id: toggle
                objectName: "power.switch." + sw.row.id
                Accessible.name: sw.row.title
                x: sw.width - width
                y: sw.above + (sw.height - sw.above - height) / 2
                checked: !!sw.row.on
                act: (on, done) => Core.call("power.firmware", { id: sw.row.id, on: on }, (ok, r) => { firmware.panel.reply("switch")(ok, r); done(ok, r) })
            }
        }
    }
}
