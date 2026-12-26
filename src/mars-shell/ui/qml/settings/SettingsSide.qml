pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: side

    required property var sections
    required property var listed
    required property string current
    required property string schemeName
    required property bool lively
    readonly property bool searching: query.text.trim() !== ""
    property var results: []
    property bool answered: false
    property bool pickWhenAnswered: false
    property string failure: ""
    property int cursor: 0
    readonly property int setupLeft: welcomeTopic.data.stage === "after" ? welcomeTopic.data.left ?? 0 : 0
    signal picked(string key)
    signal pickedRow(string key, string rowTitle)

    function focusSearch(): void {
        query.focusField()
        query.selectAll()
    }
    function search(text: string): void {
        cursor = 0
        answered = false
        pickWhenAnswered = false
        if (text.trim() === "") {
            results = []
            return
        }
        searchCall.ask(text, (ok, reply) => side.answer(text, ok, reply))
    }
    function answer(text: string, ok: bool, reply: var): void {
        if (text !== query.text || reply?.code === "superseded")
            return
        failure = ok ? "" : Format.failure(reply)
        results = ok ? reply.results ?? [] : []
        answered = true
        if (pickWhenAnswered)
            accept()
    }
    function accept(): void {
        pickWhenAnswered = searching && !answered
        if (answered && results.length > 0)
            pick(results[cursor])
    }
    function move(step: int): void {
        cursor = Math.max(0, Math.min(results.length - 1, cursor + step))
    }
    function pick(result: var): void {
        pickedRow(result.page, result.row ?? "")
    }
    function listedBefore(index: int): int {
        let before = index - 1
        while (before >= 0 && !listed.includes(sections[before].key))
            --before
        return before
    }
    function glyphOf(key: string): string {
        return sections.find(section => section.key === key)?.glyph ?? ""
    }

    Topic { id: welcomeTopic; name: "welcome" }

    NewestCall {
        id: searchCall
        act: (text, done) => Core.call("settings.search", { query: text }, done)
    }

    FlowTile {
        id: heroTile
        x: Tokens.settingsSideX
        y: Tokens.settingsSideY
        width: side.width - 2 * Tokens.settingsSideX
        height: Tokens.settingsHero
        running: side.lively
        title: "Settings"
        sub: side.schemeName
    }

    ListSearch {
        id: query
        x: Tokens.settingsSideX
        y: heroTile.y + heroTile.height + Tokens.settingsHeroBelow
        width: side.width - 2 * Tokens.settingsSideX
        onTextChanged: side.search(query.text)
        onFocusedChanged: if (!focused) side.pickWhenAnswered = false
        onStepped: step => { if (side.answered) side.move(step) }
        onAccepted: side.accept()
    }

    ScrollBox {
        id: scroll
        x: Tokens.settingsSideX
        y: query.y + query.height + Tokens.settingsHeroBelow
        width: side.width - 2 * Tokens.settingsSideX
        height: side.height - y - Tokens.settingsSideY
        ListRow {
            padX: Tokens.pad
            visible: !side.searching && side.setupLeft > 0
            onClicked: Core.call("welcome.open", {}, Core.logged("settings: finish setting up"))
            SideLabel {
                glyph: Tokens.glyphStar
                text: "Finish setting up"
                Count {
                    value: side.setupLeft
                    accent: true
                }
            }
        }
        Repeater {
            model: side.sections
            Column {
                id: entry
                required property var modelData
                required property int index
                readonly property bool chosen: modelData.key === side.current
                readonly property int before: side.listedBefore(index)
                width: scroll.width
                visible: !side.searching && side.listed.includes(modelData.key)
                onChosenChanged: if (chosen) scroll.reveal(entry, true)
                Header {
                    visible: entry.before < 0 || side.sections[entry.before].heading !== entry.modelData.heading
                    first: entry.before < 0
                    text: entry.modelData.heading
                }
                ListRow {
                    id: row
                    padX: Tokens.pad
                    selected: entry.chosen
                    onClicked: side.picked(entry.modelData.key)
                    SideLabel {
                        glyph: entry.modelData.glyph
                        text: entry.modelData.name
                        strong: row.selected
                    }
                }
            }
        }
        Repeater {
            model: side.searching ? side.results : []
            ListRow {
                id: hit
                required property var modelData
                required property int index
                readonly property bool pageItself: !modelData.row
                padX: Tokens.pad
                selected: index === side.cursor
                onSelectedChanged: if (selected) scroll.reveal(hit, false)
                onClicked: if (side.answered) side.pick(modelData)
                SideLabel {
                    glyph: side.glyphOf(hit.modelData.page)
                    text: hit.modelData.title
                    sub: hit.pageItself ? "" : hit.modelData.page_name
                    strong: hit.selected
                }
            }
        }
        EmptyState {
            visible: side.searching && side.answered && side.results.length === 0
            tone: side.failure !== "" ? "danger" : "empty"
            text: side.failure !== "" ? side.failure : "No settings match"
        }
    }

    Hairline {
        vertical: true
        anchors.right: parent.right
        height: parent.height
    }
}
