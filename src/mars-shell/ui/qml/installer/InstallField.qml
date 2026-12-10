pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: labelled

    required property string label
    property string note
    property bool bad: false
    property alias text: field.text
    property alias placeholder: field.placeholder
    property alias password: field.password
    property alias mono: field.mono
    readonly property alias field: field
    signal edited(string text)
    signal keyPressed(var event)

    implicitHeight: column.implicitHeight

    Column {
        id: column
        width: labelled.width
        spacing: Tokens.controlGap

        Txt {
            role: "header"
            text: labelled.label
        }
        Field {
            id: field
            width: parent.width
            focus: true
            error: labelled.bad
            accessibleName: labelled.label
            onEdited: text => labelled.edited(text)
            onKeyPressed: event => labelled.keyPressed(event)
        }
        Txt {
            width: parent.width
            visible: labelled.note !== ""
            role: labelled.bad ? "danger" : "caption"
            wrapMode: Text.Wrap
            text: labelled.note
        }
    }
}
