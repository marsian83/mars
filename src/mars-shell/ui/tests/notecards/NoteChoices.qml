import QtQuick

QtObject {
    signal chosen(var app, var change)
    signal settingsAsked()

    function rowsFor(note: var): var { return [] }
    function headingFor(note: var): string { return "" }
}
