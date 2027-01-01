import QtQuick

Item {
    required property var note
    property var drafts
    property int gap: 0
    property bool choosing: false
    signal activate()
    signal action(string key)
    signal copyCode()
    signal dismiss()
    signal replied(string text)
    signal choicesAsked(Item button)

    height: 20 + gap

    property int broughtBack: 0
    function back(): void { broughtBack += 1 }

    Component.onCompleted: Made.cards += 1
}
