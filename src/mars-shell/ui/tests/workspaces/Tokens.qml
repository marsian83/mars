pragma Singleton
import QtQuick

QtObject {
    readonly property var asked: ({ glyphs: 0 })

    readonly property bool reducedMotion: Motion.reduced
    readonly property string fontText: "Sans"
    readonly property string fontGlyph: "Monospace"
    readonly property string fontMarsIcons: "Serif"
    property int barText: 12
    readonly property int barHeight: 30
    readonly property int weight: Font.Normal
    readonly property int pill: 999
    readonly property real hoverBare: 0.1
    readonly property real tertiaryAlpha: 0.4
    readonly property int workspaceLabelPad: 1
    readonly property int workspaceMinSlot: 9
    readonly property int workspaceActiveExtra: 46
    readonly property int workspaceMargin: 5
    readonly property int workspaceHoverReach: 4

    function unit(x: real): real { return Math.min(1, Math.max(0, x)) }

    function isGlyph(label: string): bool {
        asked.glyphs++
        return label.startsWith("icon")
    }

    function glyphFamily(label: string): string {
        return label.startsWith("icon-mars") ? fontMarsIcons : fontGlyph
    }

    function timesAsked(): int { return asked.glyphs }
}
