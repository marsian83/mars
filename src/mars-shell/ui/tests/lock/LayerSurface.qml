import QtQuick

Window {
    enum Layer { Overlay }
    enum Keyboard { KeyboardNone }
    enum Anchor { AnchorTop, AnchorBottom, AnchorLeft, AnchorRight }

    property string name
    property string output
    property int layer
    property int anchors
    property int exclusiveZone
    property int keyboard
    property bool inputTransparent
    property bool shown
    readonly property Window window: this

    width: 320
    height: 200
    visible: shown
}
