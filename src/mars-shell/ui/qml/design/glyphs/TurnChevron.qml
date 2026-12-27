pragma ComponentBehavior: Bound
import QtQuick

Glyph {
    id: chevron

    property bool open: false
    property bool opensBelow: false

    width: Tokens.chevronWidth
    text: Tokens.glyphNext
    color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
    font.pixelSize: Tokens.secondary
    renderType: Text.QtRendering
    rotation: opensBelow ? 90 - 180 * turn.value : 90 * turn.value

    Spring { id: turn; feel: Feels.fit; target: chevron.open ? 1 : 0 }
}
