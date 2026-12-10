pragma ComponentBehavior: Bound
import QtQuick

Instantiator {
    id: others

    property string name
    property string here
    property bool shown: true
    property bool frosted: false
    readonly property list<string> outputs: here === "" ? [] : Shell.outputs.filter(output => output !== here)
    signal pressed(string output, int button, real x, real y)

    onOutputsChanged: order.follow(outputs)
    Component.onCompleted: order.follow(outputs)

    model: KeyOrder { id: order }
    delegate: LayerSurface {
        id: cover
        required property string key
        name: others.name
        output: key
        layer: LayerSurface.Overlay
        anchors: LayerSurface.AnchorTop | LayerSurface.AnchorBottom | LayerSurface.AnchorLeft | LayerSurface.AnchorRight
        exclusiveZone: -1
        keyboard: LayerSurface.KeyboardNone
        shown: others.shown
        FrostFace {
            visible: others.frosted
            width: cover.width
            height: cover.height
        }
        MouseArea {
            width: cover.width
            height: cover.height
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onPressed: mouse => others.pressed(cover.key, mouse.button, mouse.x, mouse.y)
        }
    }
}
