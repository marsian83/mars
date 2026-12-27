pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var catalog: catalogTopic.data
    readonly property var fonts: fontsTopic.data

    readonly property var remoteRows: [...textGroup.listedRows, ...codeGroup.listedRows]

    unreached: remoteRows.some(row => row.unreached)
    onAskedAgain: {
        for (const row of remoteRows)
            row.loadAgain()
    }

    Topic { id: catalogTopic; name: "fonts.catalog" }
    Topic { id: fontsTopic; name: "fonts" }
    Topic { id: linesTopic; name: "terminal.lines" }

    component FontGroup: SettingsGroup {
        id: group

        required property string kind
        required property string paragraph
        required property string letters
        property bool asksWords: false
        property list<FontRow> listedRows
        readonly property string words: asksWords ? ownWords.text.trim() : ""
        readonly property var entries: page.catalog[kind] ?? []
        readonly property var yours: page.fonts.yours?.[kind] ?? []
        readonly property string appliedId: page.fonts[kind]?.id ?? ""
        readonly property bool elsewhereBusy: page.fonts.busy === kind && !fontPick.holding && !fileChoice.running

        function pick(id: string): void {
            if (fileChoice.running)
                return
            fontPick.choose(id, (font, done) => page.run("fonts.set", { kind: group.kind, id: font }, done))
        }
        function add(path: string): void {
            if (fontPick.holding)
                return
            const args = path === "" ? { kind: group.kind } : { kind: group.kind, path: path }
            fileChoice.run(path, done => page.run("fonts.choose", args, done))
        }
        function remove(id: string): void {
            removal.run(id, done => page.run("fonts.yours_remove", { kind: group.kind, id: id }, done))
        }

        HeldPick { id: fontPick; inEffect: group.appliedId; oneAtATime: true }
        InFlight { id: fileChoice }
        InFlight { id: removal }

        Item {
            visible: group.asksWords
            width: group.width
            height: visible ? ownWords.height + Tokens.settingsCardPad + Tokens.pad : 0
            Field {
                id: ownWords
                x: Tokens.settingsCardPad
                y: Tokens.settingsCardPad
                width: parent.width - 2 * Tokens.settingsCardPad
                placeholder: "Type your own words to compare the fonts"
            }
        }
        Repeater {
            model: group.entries
            onItemAdded: (index, item) => group.listedRows = [...group.listedRows, item as FontRow]
            onItemRemoved: (index, item) => group.listedRows = group.listedRows.filter(row => row !== item)
            FontRow {
                id: listed
                required property var modelData
                required property int index
                family: modelData.family
                source: modelData.preview ?? ""
                words: group.words
                paragraph: group.paragraph
                letters: group.letters
                note: index === 0 ? "Default" : modelData.easy_to_read ? "Easy to read" : ""
                near: listedNear.near
                chosen: fontPick.shown === modelData.id
                applying: fontPick.holds(modelData.id)
                onClicked: group.pick(modelData.id)
                NearView {
                    id: listedNear
                    box: page.scroller
                    item: listed
                    ahead: Tokens.fontSeenAhead
                }
            }
        }
        Repeater {
            model: group.yours
            FontRow {
                required property var modelData
                family: modelData.family
                source: Tokens.fileUrl(modelData.file)
                words: group.words
                paragraph: group.paragraph
                letters: group.letters
                chosen: fontPick.shown === modelData.id
                applying: fontPick.holds(modelData.id) || removal.runsFor(modelData.id)
                removable: true
                onClicked: group.pick(modelData.id)
                onRemoved: group.remove(modelData.id)
            }
        }
        Item {
            width: group.width
            height: fileZone.height + 2 * Tokens.settingsCardPad
            DropZone {
                id: fileZone
                x: Tokens.settingsCardPad
                y: Tokens.settingsCardPad
                width: parent.width - 2 * Tokens.settingsCardPad
                text: "Font file…"
                busy: fileChoice.running
                onClicked: group.add("")
                onDropped: path => group.add(path)
            }
        }
    }

    SettingsGroup {
        visible: sizeRow.steps.length > 0
        TextSizeRow {
            id: sizeRow
            page: page
            textSize: page.fonts.size
            sub: "Browsers and some apps grow as whole windows. To make everything bigger, use Arrangement > Size."
        }
    }
    Header { text: "Text"; above: Tokens.groupGap; busy: textGroup.elsewhereBusy }
    FontGroup {
        id: textGroup
        kind: "text"
        asksWords: true
        paragraph: "Olympus Mons stands 21.9 km tall, about two and a half times the height of Everest. Its base is roughly the size of Arizona."
        letters: "Aa Gg Jj Qq Rr   0123456789   & ? !"
    }
    Header { text: "Code"; above: Tokens.groupGap; busy: codeGroup.elsewhereBusy }
    MissingLines {
        needing: "Ghostty needs"
        missing: linesTopic.data.theme
        ending: " to follow your theme and code font"
        topPadding: 0
        bottomPadding: Tokens.pad
    }
    FontGroup {
        id: codeGroup
        kind: "code"
        paragraph: "if (count >= 10) => items[0]\nlet total = sizes.sum() / 2;"
        letters: "0O 1lI {} [] != === -> =>"
    }
}
