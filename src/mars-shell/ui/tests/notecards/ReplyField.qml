import QtQuick

Item {
    property alias text: field.text
    property alias input: field
    property string placeholder
    property bool sending
    signal sent(string text)
    signal cancelled()

    function focusField(): void {}

    TextInput { id: field }
}
