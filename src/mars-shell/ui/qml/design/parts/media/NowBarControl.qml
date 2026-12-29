pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: control

    required property string glyph
    property GlyphSwap swap: null
    required property point inPill
    required property point inCard
    required property real open

    readonly property real opened: Tokens.unit(open)
    readonly property int glyphSize: 46
    readonly property real cardScale: 1.25
    readonly property int pillReach: 48
    readonly property int cardReach: 60
    readonly property point centre: Qt.point(inPill.x + (inCard.x - inPill.x) * open,
                                             inPill.y + (inCard.y - inPill.y) * open)

    function hits(x: real, y: real, cardOpen: bool): bool {
        const reach = cardOpen ? cardReach : pillReach
        const at = cardOpen ? inCard : inPill
        return Math.abs(x - at.x) <= reach && Math.abs(y - at.y) <= reach
    }

    SwapGlyph {
        x: control.centre.x - width / 2
        y: control.centre.y - height / 2
        scale: 1 + (control.cardScale - 1) * control.opened
        glyph: control.glyph
        swap: control.swap
        color: "white"
        font.pixelSize: control.glyphSize
    }
}
