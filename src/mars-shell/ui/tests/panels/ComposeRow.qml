import QtQuick

Item {
    readonly property MultilineField field: MultilineField {}
    property var composer
    property var mentions
    property var emojiOffer
    signal pollAsked()
    signal placeAsked()
}
