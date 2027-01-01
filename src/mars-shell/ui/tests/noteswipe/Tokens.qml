pragma Singleton
import QtQuick

QtObject {
    readonly property int card: 16
    readonly property int defaultCard: 16
    readonly property real fill: 0.1
    readonly property real hover: 0.05
    readonly property real bellGlyph: 16
    readonly property int stateMs: 100
    readonly property string glyphBell: "b"
    readonly property string glyphMore: "m"
    readonly property string glyphClose: "x"
    function heldCorner(corner: real, fallback: real, side: real): real { return corner }
}
