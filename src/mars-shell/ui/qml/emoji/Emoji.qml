pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: picker
    name: "emoji"
    hangs: false

    readonly property int cols: 9
    readonly property int cell: 40
    readonly property int headerHeight: 26
    readonly property int headerInset: 6
    readonly property int kaoCols: 3
    readonly property int kaoLineHeight: 38
    readonly property int listHeight: 300
    readonly property int searchRowHeight: 38
    readonly property int statusHeight: 26
    readonly property int tabsHeight: 35
    readonly property int cardWidth: cols * cell + Tokens.cardFrame
    readonly property int cardHeight: listHeight + searchRowHeight + statusHeight + tabsHeight + Tokens.cardFrame
    readonly property int screenEdge: 10
    readonly property int cellEmojiSize: 25
    readonly property int emojiPx: Math.round(cellEmojiSize * Tokens.emojiScale)
    readonly property int pageLines: 6
    readonly property int lastTone: 5
    readonly property int listCacheBuffer: 400

    readonly property var tabs: [
        { key: "frequent", glyph: Tokens.glyphRecent, tip: "Frequently Used", face: "symbol" },
        { key: "all", glyph: Tokens.glyphEmoji, tip: "All", face: "symbol" },
        { key: "smileys-emotion", glyph: "😀", tip: "Smileys & Emotion" },
        { key: "people-body", glyph: "👋", tip: "People & Body" },
        { key: "animals-nature", glyph: "🐻", tip: "Animals & Nature" },
        { key: "food-drink", glyph: "🍔", tip: "Food & Drink" },
        { key: "travel-places", glyph: "✈️", tip: "Travel & Places" },
        { key: "activities", glyph: "⚽", tip: "Activities" },
        { key: "objects", glyph: "💡", tip: "Objects" },
        { key: "symbols", glyph: "🔣", tip: "Symbols" },
        { key: "flags", glyph: "🏁", tip: "Flags" },
        { key: "kaomoji", glyph: "ツ", tip: "Kaomoji", face: "text" },
        { key: "kitchen", glyph: "🧪", tip: "Emoji Kitchen: mix two emoji into a sticker" }]
    readonly property string shownTab: query === "" || tab === "kaomoji" || tab === "kitchen" ? tab : ""

    keyboard: primer.priming ? LayerSurface.KeyboardNone : LayerSurface.KeyboardExclusive
    inputTransparent: primer.priming

    property string tab: "all"
    property string query: ""
    property string base: ""
    property int gen: 0
    property var rows: []
    property var flat: []
    property var lineTops: [0]
    property int sel: 0
    property var tray: []
    property int stripFor: -1
    property int stripPos: 0
    readonly property var byBase: emojiTable.byBase
    readonly property var kaoNames: emojiTable.kaoNames
    property string shownSections: ""

    function ask(): void {
        gen += 1
        const args = { gen: gen, text: query, tab: tab }
        if (base !== "")
            args.base = base
        Core.call("emoji.query", args, Core.logged("emoji: query"))
    }
    function rebuild(keep: int): void {
        const r = results.data
        if (!r || r.gen !== gen)
            return
        const asked = JSON.stringify(r.sections ?? [])
        if (asked === shownSections) {
            stripFor = -1
            sel = Math.min(keep, Math.max(0, flat.length - 1))
            grid.toTop()
            return
        }
        shownSections = asked
        const built = layout.build(r.sections ?? [], byBase, kaoNames)
        stripFor = -1
        rows = built.rows
        flat = built.cells
        lineTops = built.tops
        sel = Math.min(keep, Math.max(0, built.cells.length - 1))
        grid.toTop()
    }

    readonly property var current: flat.length ? flat[sel] : null
    readonly property bool searchEmpty: search.text === ""
    readonly property bool unreadable: !!byBase && Object.keys(byBase).length === 0 && emojiTable.ready
    readonly property string emptyText: {
        if (unreadable)
            return "Couldn't read emoji.tsv"
        if (tab === "kitchen" && kitchen.data.state !== "ready")
            return kitchen.data.msg ?? "Loading…"
        return query !== "" ? "No matches" : "Nothing used yet"
    }

    function show(newTab: string, newBase: string): void {
        tab = newTab
        base = newBase
        if (search.text !== "") {
            query = ""
            search.text = ""
        }
        ask()
        search.focusField()
    }
    function setTab(key: string): void { show(key, "") }
    function cycleTab(step: int): void {
        const keys = tabs.map(t => t.key)
        const i = query === "" ? keys.indexOf(tab) : (step > 0 ? 0 : 1)
        setTab(keys[(i + step + keys.length) % keys.length])
    }
    function openKitchen(b: string): void { show("kitchen", b) }

    function select(i: int, scroll: bool): void {
        if (!flat.length)
            return
        sel = Math.max(0, Math.min(flat.length - 1, i))
        if (scroll !== false)
            grid.reveal(flat[sel].row)
    }
    function lineHeight(kind: string): int {
        return kind === "header" ? headerHeight : kind === "kao" ? kaoLineHeight : cell
    }
    function moveVertical(lines: int): void {
        if (!flat.length)
            return
        const c = flat[sel]
        const lineRows = []
        for (let i = 0; i < rows.length; ++i)
            if (rows[i].kind !== "header")
                lineRows.push(i)
        const k = lineRows.indexOf(c.row)
        const target = rows[lineRows[Math.max(0, Math.min(lineRows.length - 1, k + lines))]]
        select(target.start + Math.min(c.col, target.cells.length - 1), true)
    }

    function reply(what: string): var { return Core.logged(`emoji: ${what}`) }
    function choose(add: bool, copy: bool): void {
        if (!flat.length)
            return
        const c = flat[sel]
        if (tab === "kitchen" && base === "") {
            openKitchen(c.key)
            return
        }
        if (EmojiAsk.asking) {
            answerAsk(c)
            return
        }
        if (c.kind === "mix") {
            const id = c.key
            close()
            Core.call("emoji.paste_sticker", { id: id, copy: copy }, reply("sticker"))
            return
        }
        if (add) {
            tray = tray.concat([c])
            return
        }
        const items = tray.concat([c])
        for (const it of items)
            if (it.kind === "emoji")
                Core.call("emoji.use", { glyph: it.key }, reply("use"))
        const text = items.map(it => it.text).join("")
        afterClose = () => Core.call(copy ? "emoji.copy" : "emoji.type", { text: text }, reply(copy ? "copy" : "type"))
        close()
    }
    function answerAsk(c: var): void {
        const emoji = c.kind === "emoji" ? c.text : ""
        const answer = EmojiAsk.take()
        if (emoji !== "") {
            Core.call("emoji.use", { glyph: c.key }, reply("use"))
            afterClose = () => answer(emoji)
        }
        close()
    }
    property var afterClose: null
    onGone: {
        const then = afterClose
        afterClose = null
        primer.priming = false
        tray = []
        stripFor = -1
        base = ""
        tab = "all"
        query = ""
        search.text = ""
        Qt.callLater(() => gc())
        if (then)
            then()
    }
    onClosing: EmojiAsk.drop()

    function openStrip(): void {
        const c = current
        if (!c || c.kind !== "emoji" || !c.tones || !c.tones.length)
            return
        stripFor = sel
        const tones = byBase[c.key] ? byBase[c.key].tones : c.tones
        stripPos = Math.max(0, tones.indexOf(c.text) + 1)
    }
    function pickTone(add: bool, copy: bool): void {
        if (stripFor < 0)
            return
        const c = flat[stripFor]
        Core.call("emoji.tone", { glyph: c.key, tone: stripPos }, reply("tone"))
        const glyph = stripPos ? c.tones[stripPos - 1] : c.key
        const keep = stripFor
        stripFor = -1
        shownSections = ""
        flat[keep].text = glyph
        sel = keep
        choose(add, copy)
    }

    onKeyPressed: event => keys.handle(event)

    onKeepWindowChanged: if (keepWindow) primer.arm()
    onAgain: {
        if (primer.priming) {
            primer.priming = false
            beginOpen()
            search.focusField()
        }
    }
    EmojiPrimer { id: primer; panel: picker }

    onOpening: {
        if (!primer.opening)
            primer.priming = false
        beginOpen()
    }

    function beginOpen(): void {
        tab = "all"
        query = ""
        base = ""
        ask()
        presence.x = Math.round((width - cardWidth) / 2)
        presence.y = Math.round((height - cardHeight) / 3)
        presence.originPx = Qt.point(cardWidth / 2, 0)
        placing = true
        Core.call("emoji.place", { width: cardWidth, height: cardHeight }, (ok, r) => {
            Core.logged("emoji: place")(ok, r)
            if (ok)
                picker.placeAt(r)
            picker.placed()
        })
        search.focusField()
    }

    function placeAt(r: var): void {
        if (placing && Shell.pinnedOutput === "" && r.monitor)
            output = r.monitor
        presence.x = Math.max(screenEdge, Math.min(r.x, width - cardWidth - screenEdge))
        presence.y = Math.max(screenEdge, Math.min(r.y, height - cardHeight - screenEdge))
        if (r.origin)
            presence.originPx = Qt.point(r.origin[0], r.origin[1])
    }

    Topic { id: results; name: "emoji.results" }
    Topic { id: kitchen; name: "emoji.kitchen" }
    Topic { id: mixes; name: picker.inUse && picker.base !== "" ? "emoji.mixes/" + encodeURIComponent(picker.base) : "" }
    readonly property bool mixesReady: mixes.ready
    readonly property var stickerPaths: {
        const paths = {}
        for (const row of mixes.list)
            if (row.path)
                paths[row.id] = row.path
        return paths
    }
    property var stickersAsked: ({})
    function wantSticker(id: string): void {
        if (stickersAsked[id])
            return
        stickersAsked[id] = true
        Core.call("emoji.sticker", { id: id }, reply("sticker"))
    }
    onBaseChanged: stickersAsked = ({})
    Connections {
        target: results
        function onChanged() { picker.rebuild(0) }
    }
    EmojiTable {
        id: emojiTable
        onIndexed: {
            picker.shownSections = ""
            picker.rebuild(picker.sel)
        }
    }

    EmojiLayout {
        id: layout
        panel: picker
    }

    EmojiKeys {
        id: keys
        panel: picker
    }

    PanelCard {
        id: card
        opacity: primer.priming ? primer.cardOpacity : 1
        blurred: !primer.priming
        cardWidth: picker.cardWidth
        height: picker.cardHeight

        Item {
            width: parent.width
            height: picker.searchRowHeight
            Field {
                id: search
                objectName: "emoji.search"
                width: parent.width
                kind: "search"
                Concentric.minimum: Tokens.controlCorner(height)
                radius: Concentric.largest
                placeholder: "Search"
                onEdited: text => {
                    const q = text.trim()
                    if (q !== picker.query) {
                        picker.query = q
                        picker.ask()
                    }
                }
                onAccepted: picker.choose(false, false)
                onKeyPressed: event => keys.handle(event)
            }
        }

        EmojiGrid {
            id: grid
            width: parent.width
            panel: picker
        }

        StatusLine {
            width: parent.width
            panel: picker
        }

        GlyphTabs {
            width: parent.width
            height: implicitHeight
            choices: picker.tabs
            current: picker.shownTab
            namePrefix: "emoji.tab."
            onPicked: key => picker.setTab(key)
        }
    }
}