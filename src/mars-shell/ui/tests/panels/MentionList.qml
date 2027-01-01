import QtQuick

Item {
    property ChatView chatView
    property MultilineField field
    signal chosen(string name, string id)
    function shut(): bool { return false }
}
