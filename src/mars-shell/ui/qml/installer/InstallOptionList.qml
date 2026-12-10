pragma ComponentBehavior: Bound
import QtQuick

Group {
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
    signal chose(var entry)
    signal entered()

    function enter(): void {
        choices.enter()
    }

    width: parent ? parent.width : implicitWidth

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
                    enabled: list.usableOf(modelData)
                    onClicked: list.chose(modelData)
                    onEntered: list.entered()
                }
            }
        }
    }
}
