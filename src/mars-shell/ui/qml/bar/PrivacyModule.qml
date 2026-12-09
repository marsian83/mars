pragma ComponentBehavior: Bound
import QtQuick

Reveal {
    id: reveal

    required property Topic capture
    readonly property alias module: privacyModule
    readonly property list<var> apps: capture.data.apps ?? []

    open: apps.length > 0
    keepRoom: false

    BarModule {
        id: privacyModule
        status: false
        iconShown: reveal.revealed
        glyph: Tokens.glyphShareScreen
        glyphColor: Tokens.inUseScreen
        tooltip: reveal.apps.length === 1 ? Format.inUseSentence(reveal.apps[0])
               : `${reveal.apps.length} apps are using your screen`
        leftClick: () => Shell.dispatch("toggle", "privacy")
    }
}
