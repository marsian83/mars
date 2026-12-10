pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: list

    required property var entries
    required property string chosen
    required property string name
    property var idOf: entry => entry.id
    property var titleOf: entry => entry.name
    property var subOf: entry => ""
    property var captionOf: entry => ""
    property var glyphOf: entry => ""
    property var usableOf: entry => true
    property var noteOf: entry => ""
    readonly property var chosenEntry: entries.find(entry => list.idOf(entry) === list.chosen) ?? null
    signal chose(var entry)
    signal entered()

    function enter(): void {
        choices.enter()
    }

    width: parent ? parent.width : implicitWidth
    spacing: Tokens.controlGap

    Group {
        width: list.width

        RowGroup {
            id: choices
            width: list.width
            height: column.implicitHeight
            Accessible.name: list.name
            onMoved: row => row.clicked()

            Column {
                id: column
                width: parent.width

                Repeater {
                    model: list.entries

                    InstallChoiceLine {
                        required property var modelData
                        title: list.titleOf(modelData)
                        sub: list.subOf(modelData)
                        caption: list.captionOf(modelData)
                        glyph: list.glyphOf(modelData)
                        chosen: list.idOf(modelData) === list.chosen
                        usable: list.usableOf(modelData)
                        onClicked: list.chose(modelData)
                        onEntered: list.entered()
                    }
                }
            }
        }
    }
    ChoiceNote {
        width: list.width
        refused: list.chosenEntry !== null && !list.usableOf(list.chosenEntry)
        text: list.chosenEntry !== null ? list.noteOf(list.chosenEntry) : ""
    }
}
