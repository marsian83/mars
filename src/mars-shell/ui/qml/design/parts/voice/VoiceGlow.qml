pragma ComponentBehavior: Bound
import QtQuick

Glow {
    id: glow

    required property string mode
    required property real clock
    required property real auraAmount
    required property real glowAmount
    required property real checkAmount
    required property real ripplePeriod
    readonly property real restLevel: 0.2
    readonly property real layerAlpha: 0.68
    readonly property real flow: Tokens.reducedMotion ? 0 : clock
    readonly property real v: Tokens.unit(auraAmount)
    readonly property real strength: mode === "working" ? Tokens.unit(glowAmount) * (0.45 + 0.2 * Math.sin(flow * 2 * Math.PI / ripplePeriod))
                                   : mode === "done" ? v * (1 - 0.7 * Tokens.unit(checkAmount))
                                   : Tokens.unit(glowAmount) * (restLevel + (1 - restLevel) * v)

    readonly property bool lit: strength >= 0.01

    visible: lit
    layers: [at(Theme.accent, -5, 4, 0.9, 0), at(Theme.purple, 5, 4, 0.7, 2.1), at(Theme.teal, 0, 5, 1.3, 4.2)]

    function at(c: color, dx: real, drift: real, speed: real, phase: real): var {
        return [Theme.alpha(c, layerAlpha * strength), dx + drift * Math.sin(flow * speed + phase),
                2 * Math.sin(flow * speed * 0.8 + phase), 1 + 5 * v, 18]
    }
}
