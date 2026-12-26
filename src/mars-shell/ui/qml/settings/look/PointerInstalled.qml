pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: section

    required property var themes
    required property string chosen
    required property string building
    required property ScrollBox box
    signal picked(string theme, string colour)

    readonly property real room: width - 2 * Tokens.settingsCardPad
    readonly property int across: Math.max(1, Math.floor((room + Tokens.fieldGap) / (Tokens.schemeCardWidth + Tokens.fieldGap)))
    readonly property int lines: visible ? Math.ceil(themes.length / across) : 0
    readonly property int selected: themes.findIndex(theme => theme.id === chosen)

    function showSelection(): void {
        if (selected >= 0 && list.visible)
            list.reveal(Math.floor(selected / across))
    }
    function revealChoice(): void {
        if (visible && selected >= 0) {
            showSelection()
            box.reveal(section, true)
        }
    }

    onSelectedChanged: Qt.callLater(showSelection)
    onLinesChanged: Qt.callLater(showSelection)
    onAcrossChanged: Qt.callLater(showSelection)

    Loader {
        active: section.lines === 1
        sourceComponent: ThemeLine { index: 0 }
    }

    ScrollList {
        id: list
        visible: section.lines > 1
        width: section.width
        height: Math.min(Tokens.pickListHeight, Math.max(Tokens.roomyRow, contentHeight))
        model: visible ? section.lines : 0
        delegate: ThemeLine {}
    }

    component ThemeLine: Row {
        id: line

        required property int index
        readonly property int start: index * section.across
        leftPadding: Tokens.settingsCardPad
        topPadding: index === 0 ? Tokens.settingsCardPad : Tokens.fieldGap / 2
        bottomPadding: index === section.lines - 1 ? Tokens.settingsCardPad : Tokens.fieldGap / 2
        spacing: Tokens.fieldGap

        Repeater {
            model: section.themes.slice(line.start, line.start + section.across)
            PointerCard {
                id: card

                required property var modelData
                width: (section.room - (section.across - 1) * line.spacing) / section.across
                name: modelData.name
                sourceName: modelData.source === "imported" ? "From file" : "Installed"
                chosen: modelData.id === section.chosen
                busy: modelData.id === section.building
                pictures: drawn.reply ?? ({})
                onPicked: if (!chosen) section.picked(modelData.id, modelData.colours[0].id)
                onLost: drawn.lost()
                onLoaded: drawn.loaded()

                CoreReplies { id: drawings; verb: "pointer.pictures" }
                AskWhenNear {
                    id: drawn
                    box: section.box
                    item: card
                    ahead: Tokens.pointerSeenAhead
                    from: drawings
                    args: ({ theme: card.modelData.id, revision: card.modelData.revision })
                }
            }
        }
    }
}
