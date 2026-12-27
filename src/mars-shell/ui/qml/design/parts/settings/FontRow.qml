pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string family
    required property string paragraph
    required property string letters
    property string source: ""
    property string words: ""
    property string note: ""
    property bool near: true
    property bool removable: false
    property bool applying: false
    property bool chosen: false
    signal removed()

    property bool seen: false
    property bool unreached: false
    property int attempt: 0
    readonly property string shownFace: source === "" ? family : loaded.status === FontLoader.Ready ? loaded.name : ""

    function loadAgain(): void {
        if (loaded.status === FontLoader.Error)
            attempt += 1
    }

    onNearChanged: seen = seen || near
    Component.onCompleted: seen = near

    title: words !== "" ? words : family
    foundAs: family
    titleRole: "specimen"
    face: shownFace === "" ? Tokens.fontText : shownFace
    value: words !== "" ? family : note
    clickable: true
    busy: waiting.shown
    expanded: chosen
    detailChevron: false
    spokenRole: Accessible.RadioButton
    spokenChosen: chosen

    leadControl: Component {
        RadioDot { chosen: row.chosen }
    }

    trail: row.removable ? removeButton : null
    detail: Component {
        Column {
            x: 2 * Tokens.pad + row.leadWidth
            width: row.width - x - Tokens.pad
            bottomPadding: Tokens.pad
            spacing: Tokens.controlGap
            Txt {
                width: Math.min(parent.width, Tokens.readWidth)
                role: "body"
                size: Tokens.headline
                font.family: row.face
                wrapMode: Text.Wrap
                text: row.paragraph
            }
            Txt {
                width: Math.min(parent.width, Tokens.readWidth)
                role: "sub"
                size: Tokens.body
                font.family: row.face
                wrapMode: Text.Wrap
                text: row.letters
            }
        }
    }

    Component {
        id: removeButton
        GlyphButton {
            glyph: Tokens.glyphClose
            glyphSize: Tokens.secondary
            glyphAlpha: Tokens.secondaryAlpha
            tip: "Remove"
            onClicked: row.removed()
        }
    }
    FontLoader {
        id: loaded
        source: !row.seen ? "" : row.attempt === 0 ? row.source : `${row.source}#${row.attempt}`
        onStatusChanged: {
            if (status === FontLoader.Error)
                row.unreached = true
            else if (status === FontLoader.Ready)
                row.unreached = false
        }
    }
    Pending { id: waiting; active: row.applying || loaded.status === FontLoader.Loading }
}
