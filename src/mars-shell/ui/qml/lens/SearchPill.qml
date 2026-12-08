pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: bottomPill

    required property Lens lens
    readonly property alias field: search
    readonly property int fieldWidth: 440
    readonly property int fieldHeight: 48
    readonly property int fieldStart: 14
    readonly property int fieldEnd: 6
    readonly property int badgeSide: 44
    readonly property int around: 6
    readonly property int gap: 8

    origin: Qt.point(0.5, 1)
    lift: 40
    shrink: 0.7

    Glass {
        pill: true
        blurred: false
        ground: 1
        inset: bottomPill.around
        Row {
            spacing: bottomPill.gap

            RoundedBox {
                width: bottomPill.fieldWidth
                height: bottomPill.fieldHeight
                radius: height / 2
                color: Theme.alpha(Theme.fg, Tokens.fill)
                Glyph {
                    id: lead
                    x: bottomPill.fieldStart
                    anchors.verticalCenter: parent.verticalCenter
                    text: Tokens.glyphSearch
                }
                Field {
                    id: search
                    objectName: "lens.search"
                    kind: "bare"
                    x: lead.x + lead.width + bottomPill.around
                    width: parent.width - x - bottomPill.fieldEnd
                    anchors.verticalCenter: parent.verticalCenter
                    placeholder: "Search, or circle something"
                    onAccepted: bottomPill.lens.searchTyped(text.trim())
                    onKeyPressed: event => bottomPill.lens.keys.pressed(event, true)
                }
            }

            Badge {
                objectName: "lens.textMode"
                anchors.verticalCenter: parent.verticalCenter
                side: bottomPill.badgeSide
                glyph: Tokens.glyphLanguage
                clickable: true
                tone: bottomPill.lens.mode === "text" ? "on" : ""
                busy: bottomPill.lens.waitingForWords
                tip: bottomPill.lens.screenError !== "" ? bottomPill.lens.screenError
                   : bottomPill.lens.waitingForWords ? "Reading the screen's text…" : "Select text (Tab)"
                onClicked: bottomPill.lens.setMode(bottomPill.lens.mode === "text" ? "circle" : "text")
            }
            Badge {
                objectName: "lens.translateScreen"
                anchors.verticalCenter: parent.verticalCenter
                side: bottomPill.badgeSide
                glyph: Tokens.glyphTranslate
                clickable: true
                tone: bottomPill.lens.overlayOn ? "on" : ""
                tip: "Translate the screen in place"
                onClicked: bottomPill.lens.translateScreen(!bottomPill.lens.overlayOn)
            }
            Badge {
                objectName: "lens.language"
                anchors.verticalCenter: parent.verticalCenter
                side: bottomPill.badgeSide
                label: bottomPill.lens.languageCode.toUpperCase()
                clickable: true
                tip: `Translate into ${bottomPill.lens.languageName} (click: next, right-click: previous, ⇧T)`
                onClicked: bottomPill.lens.cycleLanguage(1)
                onSecondaryClicked: bottomPill.lens.cycleLanguage(-1)
            }
        }
    }
}
