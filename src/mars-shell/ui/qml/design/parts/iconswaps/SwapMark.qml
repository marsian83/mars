pragma ComponentBehavior: Bound
import QtQuick

Glyph {
    id: mark

    required property IconSwap icon
    readonly property real above: IconSwaps.middleOverBaseline * icon.em - baselineOffset

    x: -IconSwaps.widest([text], icon.em) / 2
    y: above
    font.pixelSize: icon.em
    color: icon.ink
    renderType: Text.CurveRendering
}
