pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: sheet

    required property Lens lens
    required property int sheetWidth
    readonly property var selection: lens.selection
    readonly property alias text: found.text
    readonly property alias query: queryField.text
    readonly property alias field: queryField
    readonly property real cardHeight: height - Tokens.card
    readonly property int padX: 18
    readonly property int padTop: 8
    readonly property int padBottom: 18
    readonly property int grabberWidth: 40
    readonly property int grabberHeight: 4
    readonly property int grabberAbove: 2
    readonly property int grabberBelow: 12
    readonly property int thumbSide: 40
    readonly property int fieldPad: 4
    readonly property int fieldGap: 10
    readonly property int searchSide: 36
    readonly property int actionsAbove: 12
    readonly property int actionsBelow: 4
    readonly property int bodyMost: 240
    property int shownId: -1
    property bool shownReading: false
    readonly property var actions: [
        { name: "lens", glyph: Tokens.glyphLens, text: "Lens", key: "L" },
        { name: "search", glyph: Tokens.glyphSearch, text: "Search", key: "S" },
        { name: "copy", glyph: Tokens.glyphCopy, text: "Copy text", key: "⏎" },
        { name: "translate", glyph: Tokens.glyphTranslate, text: "Translate", key: "T" },
        { name: "image", glyph: Tokens.glyphImage, text: "Copy image", key: "I" },
        { name: "save", glyph: Tokens.glyphSave, text: "Save", key: "Ctrl S" }
    ]

    function follow(): void {
        if (!selection)
            return
        if (selection.id !== shownId) {
            shownId = selection.id
            queryField.setText(selection.query)
            found.text = selection.text
            body.toTop()
        } else if (shownReading && !selection.reading) {
            found.text = selection.text
        }
        shownReading = selection.reading
    }
    onSelectionChanged: follow()

    width: sheetWidth
    origin: Qt.point(0.5, 1)
    lift: 90
    shrink: 0.96

    Glass {
        width: sheet.sheetWidth
        blurred: false
        ground: 1
        Column {
            width: sheet.sheetWidth - 2 * sheet.padX - 2
            x: sheet.padX
            topPadding: sheet.padTop

            Item {
                width: parent.width
                height: sheet.grabberAbove + sheet.grabberHeight + sheet.grabberBelow
                RoundedBox {
                    y: sheet.grabberAbove
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: sheet.grabberWidth
                    height: sheet.grabberHeight
                    radius: height / 2
                    color: Theme.alpha(Theme.fg, Tokens.quietAlpha)
                }
            }

            RoundedBox {
                width: parent.width
                height: Tokens.heroHeight + 2 * sheet.fieldPad
                radius: height / 2
                color: Theme.alpha(Theme.fg, Tokens.fill)
                Row {
                    x: sheet.fieldPad
                    width: parent.width - 2 * sheet.fieldPad
                    anchors.verticalCenter: parent.verticalCenter
                    leftPadding: sheet.fieldPad
                    spacing: sheet.fieldGap
                    RoundImage {
                        id: thumb
                        width: Math.round(sheet.thumbSide * (sheet.selection ? sheet.selection.thumbAspect : 1))
                        height: sheet.thumbSide
                        anchors.verticalCenter: parent.verticalCenter
                        radius: Tokens.small
                        source: sheet.selection && sheet.selection.thumb !== "" ? "file://" + sheet.selection.thumb : ""
                    }
                    Field {
                        id: queryField
                        objectName: "lens.query"
                        kind: "bare"
                        width: parent.width - sheet.fieldPad - thumb.width - spin.width - sheet.searchSide - 3 * sheet.fieldGap
                        anchors.verticalCenter: parent.verticalCenter
                        placeholder: sheet.selection && sheet.selection.kind === "area" ? "Search this image, or type a question" : ""
                        onAccepted: sheet.lens.sheetQuery(text.trim())
                        onKeyPressed: event => sheet.lens.keys.pressed(event, true)
                    }
                    Spinner {
                        id: spin
                        anchors.verticalCenter: parent.verticalCenter
                        spinning: sheet.lens.busy
                    }
                    Badge {
                        anchors.verticalCenter: parent.verticalCenter
                        side: sheet.searchSide
                        glyph: Tokens.glyphSearch
                        clickable: true
                        tip: "Search (Enter in the field)"
                        onClicked: sheet.lens.sheetQuery(queryField.text.trim())
                    }
                }
            }

            Item {
                width: parent.width
                height: sheet.actionsAbove + actionRow.height + sheet.actionsBelow
                Row {
                    id: actionRow
                    y: sheet.actionsAbove
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: 8
                    Repeater {
                        model: sheet.actions
                        PillButton {
                            required property var modelData
                            objectName: "lens.action." + modelData.name
                            large: true
                            glyph: modelData.glyph
                            text: modelData.text
                            keycap: modelData.key
                            enabledPill: (modelData.name !== "copy" && modelData.name !== "translate") || found.text.trim() !== ""
                            onClicked: sheet.lens.act(modelData.name)
                        }
                    }
                }
            }

            ScrollBox {
                id: body
                width: parent.width
                maxHeight: sheet.bodyMost
                TranslationPart { width: body.width; lens: sheet.lens }
                FoundText { id: found; width: body.width; lens: sheet.lens }
                CodeRows { width: body.width; lens: sheet.lens }
            }

            Item {
                width: parent.width
                height: sheet.padBottom + Tokens.card
            }
        }
    }
}
