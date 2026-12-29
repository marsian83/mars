import QtQuick

Item {
    width: 400
    height: 2000
    readonly property int made: Made.cards

    function show(rows: var): void { Topics.byName["notify.list"].list = rows }

    Notifications { width: 400 }
}
