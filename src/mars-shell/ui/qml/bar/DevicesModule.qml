pragma ComponentBehavior: Bound
import QtQuick

BarModule {
    id: module

    required property var link
    readonly property int finished: link.finished ?? 0
    readonly property bool several: link.glyph === "devices"
    readonly property var glyphs: ({ phone: Tokens.glyphPhone, tablet: Tokens.glyphTablet, devices: Tokens.glyphPhone })
    property int shownFinished: 0

    onFinishedChanged: {
        if (finished > shownFinished && Window.window && Window.window.visible) {
            nudge.setScale(Tokens.finishedPop, false, Feels.pop)
            nudge.setScale(1, true, Feels.pop)
        }
        shownFinished = finished
    }

    tooltip: link.tooltip ?? ""
    dropReady: drag.data.active === true && drag.data.sendable === true
    icon: Component {
        RingedGlyph {
            glyph: module.glyphs[module.link.glyph] ?? Tokens.glyphPhone
            behind: module.several ? Tokens.glyphTabletOutline : ""
            glyphSize: module.glyphSize
            color: module.glyphColor
            progress: module.link.progress ?? -1
        }
    }
    leftClick: () => Shell.dispatch("toggle", "devices")

    Topic { id: drag; name: "drag" }
}
