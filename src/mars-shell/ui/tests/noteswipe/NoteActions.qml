import QtQuick

Item {
    property var note
    property var drafts
    property string cardName
    signal action(string key)
    signal copyCode()
    signal replied(string text)
}
