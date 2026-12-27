pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: header

    required property bool scientific
    required property bool historyButton
    readonly property var keypads: [{ key: "simple", name: "Simple" }, { key: "scientific", name: "Scientific" }]
    signal keypadPicked(bool scientific)
    signal historyAsked(Item button)
    signal settingsAsked(Item button)

    implicitHeight: Tokens.pad + Tokens.buttonHeight

    Segmented {
        x: Tokens.pad
        y: Tokens.pad + (Tokens.buttonHeight - height) / 2
        activeFocusOnTab: false
        choices: header.keypads
        chosen: header.scientific ? "scientific" : "simple"
        onPicked: key => header.keypadPicked(key === "scientific")
    }

    Row {
        x: header.width - Tokens.pad - width
        y: Tokens.pad
        spacing: Tokens.gap

        GlyphButton {
            id: historyGlyph
            visible: header.historyButton
            width: Tokens.buttonHeight
            height: Tokens.buttonHeight
            glyph: Tokens.glyphHistory
            glyphAlpha: Tokens.secondaryAlpha
            tip: "History"
            activeFocusOnTab: false
            onClicked: header.historyAsked(historyGlyph)
        }
        GlyphButton {
            id: settings
            width: Tokens.buttonHeight
            height: Tokens.buttonHeight
            corner: Tokens.control
            glyph: Tokens.glyphMore
            glyphAlpha: Tokens.secondaryAlpha
            tip: "Settings"
            activeFocusOnTab: false
            onClicked: header.settingsAsked(settings)
        }
    }
}
