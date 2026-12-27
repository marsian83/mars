pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: mark

    property string kind
    property int face: 36
    property bool pops: false

    readonly property real innerShare: 0.26
    readonly property int innerLeast: 7
    readonly property int ring: 2
    readonly property int awayStroke: 2
    readonly property int glyphRoom: 2
    readonly property real popFrom: 0.4
    readonly property int inner: Math.max(innerLeast, Math.round(face * innerShare))
    readonly property int outer: inner + 2 * ring
    readonly property bool away: kind.startsWith("away")
    readonly property bool paused: kind.endsWith("-paused")
    readonly property bool huddle: kind === "huddle"
    readonly property color ink: away ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.green
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    width: outer
    height: outer
    visible: kind !== ""

    property string _shown: kind
    onKindChanged: {
        if (pops && _shown !== "" && kind !== "" && kind !== _shown && mapped) {
            setScale(popFrom, false, Feels.pop)
            setScale(1, true, Feels.pop)
        }
        _shown = kind
    }

    RoundedBox {
        width: mark.outer
        height: mark.outer
        radius: width / 2
        color: Theme.bg
        RoundedBox {
            visible: !mark.paused && !mark.huddle
            x: mark.ring
            y: mark.ring
            width: mark.inner
            height: mark.inner
            radius: width / 2
            color: mark.away ? "transparent" : mark.ink
            border.width: mark.away ? mark.awayStroke : 0
            border.color: mark.ink
        }
        Glyph {
            visible: mark.paused || mark.huddle
            anchors.fill: parent
            text: mark.huddle ? Tokens.glyphHuddle : Tokens.glyphPaused
            font.pixelSize: mark.inner + mark.glyphRoom
            color: mark.ink
        }
    }
}
