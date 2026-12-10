pragma ComponentBehavior: Bound
import QtQuick

RoundedBox {
    id: card
    property string text
    property color ground: defaultGround
    property bool editable: false
    property string hint
    readonly property alias typed: field.text
    readonly property int textSize: typedLength < shortText ? bigSize : typedLength < longText ? middleSize : smallSize
    readonly property int typedLength: editable ? field.text.length : text.length
    readonly property real hintAlpha: 0.55
    function focusField(): void { field.forceActiveFocus() }
    function clear(): void { field.text = "" }
    readonly property color defaultGround: "#243640"
    readonly property int shortText: 60
    readonly property int longText: 160
    readonly property int bigSize: 34
    readonly property int middleSize: 26
    readonly property int smallSize: 19
    readonly property int textPad: 40
    readonly property real upright: 9 / 16
    readonly property int maxChars: 28

    Concentric.minimum: Tokens.control
    radius: Concentric.largest
    color: ground

    Text {
        id: line
        visible: !card.editable
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * card.textPad, contentWidthLimit.advanceWidth)
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        color: "white"
        font.family: Tokens.fontText
        font.weight: Font.Medium
        font.pixelSize: card.textSize
        renderType: Text.NativeRendering
        text: card.text
        TextMetrics { id: contentWidthLimit; font: line.font; text: "M".repeat(card.maxChars) }
    }
    TextEdit {
        id: field
        visible: card.editable
        anchors.centerIn: parent
        width: parent.width - 2 * card.textPad
        horizontalAlignment: TextEdit.AlignHCenter
        wrapMode: TextEdit.WrapAtWordBoundaryOrAnywhere
        color: "white"
        selectionColor: Tokens.selection
        font.family: Tokens.fontText
        font.weight: Font.Medium
        font.pixelSize: card.textSize
        renderType: Text.NativeRendering
        Text {
            visible: field.text === ""
            anchors.centerIn: parent
            text: card.hint
            color: Qt.rgba(1, 1, 1, card.hintAlpha)
            font: field.font
            renderType: Text.NativeRendering
        }
    }
}
