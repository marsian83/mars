pragma ComponentBehavior: Bound
import QtQuick

PickRow {
    id: line

    property string glyph
    property bool chosen: false
    property bool usable: true
    signal entered()

    selected: chosen
    glyphLead: true
    lead: ({ glyph: line.chosen ? Tokens.glyphCheck : line.glyph })
    opacity: usable ? 1 : Tokens.disabledAlpha
    Keys.onReturnPressed: line.entered()
    Keys.onEnterPressed: line.entered()
    Accessible.role: Accessible.RadioButton
    Accessible.name: line.title
    Accessible.description: line.sub
    Accessible.checkable: true
    Accessible.checked: line.chosen
}
