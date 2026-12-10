pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: row

    required property var options
    required property Component sample
    property string chosen
    property var act: null

    spacing: Tokens.trailGap

    HeldPick { id: hold; inEffect: row.chosen }

    Repeater {
        model: row.options
        SampleChoice {
            id: choice
            required property var modelData
            name: choice.modelData.name
            chosen: choice.modelData.key === hold.shown
            busy: hold.holds(choice.modelData.key)
            onPicked: hold.choose(choice.modelData.key, row.act)

            Loader {
                id: drawn
                anchors.fill: parent
                sourceComponent: row.sample
            }
            Binding { target: drawn.item; property: "key"; value: choice.modelData.key }
            Binding { target: drawn.item; property: "corner"; value: choice.corner }
        }
    }
}
