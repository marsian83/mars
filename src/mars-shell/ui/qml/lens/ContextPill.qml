pragma ComponentBehavior: Bound
import QtQuick

PlacedPill {
    id: context

    property var choices: []
    signal chose(string name)

    preferAbove: true

    Glass {
        pill: true
        packed: true
        blurred: false
        ground: 1
        inset: 4
        Row {
            spacing: 2
            Repeater {
                model: context.choices
                Button {
                    required property string modelData
                    objectName: "lens.context." + modelData
                    rounded: true
                    text: modelData
                    onClicked: context.chose(modelData)
                }
            }
        }
    }
}
