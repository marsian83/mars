pragma ComponentBehavior: Bound
import QtQuick

LayerSurface {
    id: toasts
    name: "toasts"
    layer: LayerSurface.Overlay
    anchors: LayerSurface.AnchorTop | (atEnd ? LayerSurface.AnchorRight : LayerSurface.AnchorLeft)
    keyboard: writing ? LayerSurface.KeyboardOnDemand : LayerSurface.KeyboardNone
    exclusiveZone: -1
    marginTop: Tokens.barReach

    required property Topic history
    required property var handlers
    required property ReplyDrafts drafts
    readonly property bool writing: core.list.some(r => r.id in drafts.texts && (r.summary === undefined || !!r.reply))
    readonly property bool atEnd: barTopic.data.logo === "right"

    readonly property int cardWidth: Tokens.toastWidth
    readonly property int reflowMs: Tokens.slideMs
    readonly property int edgeRoom: Tokens.gap
    readonly property int shadowSide: Tokens.shadowPackedRoom[0]
    readonly property int cardX: atEnd ? shadowSide : edgeRoom
    implicitWidth: cardWidth + edgeRoom + shadowSide
    implicitHeight: 760

    property var cache: ({})
    property bool held: false
    property string menuFor
    readonly property alias menu: menuLayer

    onWritingChanged: {
        holdNow()
        if (writing)
            takeKeyboard()
    }

    function remember(): void {
        const c = Object.assign({}, cache)
        for (const r of core.list) {
            if (r.summary !== undefined) {
                c[r.id] = r
            } else if (history.rows) {
                const i = history.rows.indexOf(r.id)
                if (i >= 0)
                    c[r.id] = history.rows.get(i)
            }
        }
        cache = c
    }

    function sync(): void {
        remember()
        const want = core.list.map(r => r.id)
        for (let i = 0; i < items.count; ++i) {
            const it = items.get(i)
            if (!it.leaving && want.indexOf(it.tid) < 0)
                items.setProperty(i, "leaving", true)
        }
        if (told.othersSee)
            dropWords()
        for (let k = want.length - 1; k >= 0; --k) {
            let have = false
            for (let i = 0; i < items.count; ++i)
                if (items.get(i).tid === want[k] && !items.get(i).leaving)
                    have = true
            if (!have)
                items.insert(0, { tid: want[k], leaving: false })
        }
        if (items.count > 0 && !shown)
            shown = true
        Qt.callLater(region)
    }

    function holds(tid: string): bool {
        for (let i = 0; i < items.count; ++i)
            if (items.get(i).tid === tid)
                return true
        return false
    }

    function drop(tid: string): void {
        for (let i = 0; i < items.count; ++i) {
            if (items.get(i).tid === tid && items.get(i).leaving) {
                items.remove(i)
                break
            }
        }
        if (!holds(tid)) {
            const c = Object.assign({}, cache)
            delete c[tid]
            cache = c
        }
        if (items.count === 0) {
            hold(false)
            shown = false
        } else {
            Qt.callLater(region)
        }
    }

    function dropWords(): void {
        for (let i = items.count - 1; i >= 0; --i) {
            const { tid, leaving } = items.get(i)
            const at = history.rows ? history.rows.indexOf(tid) : -1
            const shown = cache[tid]
            if (leaving && shown && (shown.transient || (at >= 0 && history.rows.get(at).summary === shown.summary)))
                drop(tid)
        }
    }

    function region(): void {
        const places = []
        for (let i = 0; i < stack.children.length; ++i) {
            const place = stack.children[i].place
            if (place)
                places.push(place)
        }
        setInputItems(places)
    }

    function holdNow(): void { hold(anyHovered() || writing || menuLayer.isOpen) }
    function offerChoices(note: var, button: Item): void {
        const at = button.mapToItem(null, 0, 0, button.width, button.height)
        const left = atEnd ? screenSize.width - width : 0
        menuFor = note.id
        menuLayer.under(Qt.rect(left + at.x, marginTop + at.y, at.width, at.height), handlers.choices.rowsFor(note), handlers.choices.headingFor(note))
    }
    function hold(on: bool): void {
        if (on === held)
            return
        held = on
        Core.call("notify.hold", { on: on }, Core.logged("toasts: hold"))
    }

    Topic { id: core; name: "notify.toasts" }
    Topic { id: barTopic; name: "bar" }
    Topic { id: notifyTopic; name: "notify" }
    QuietTold { id: told; notify: notifyTopic.data }
    Connections {
        target: core
        function onListChanged() { toasts.sync() }
    }
    Connections {
        target: toasts.history
        function onListChanged() { toasts.remember() }
    }
    ListModel { id: items }
    MenuLayer {
        id: menuLayer
        name: "toast-menu"
        output: toasts.screenName
        onIsOpenChanged: {
            if (!isOpen)
                toasts.menuFor = ""
            toasts.holdNow()
        }
    }

    Column {
        id: stack
        width: toasts.implicitWidth
        Repeater {
            model: items
            Reveal {
                id: slot
                required property string tid
                required property bool leaving
                readonly property alias card: noteCard
                readonly property alias place: presence
                vertical: true
                clips: false
                open: false
                onRevealedChanged: Qt.callLater(toasts.region)
                Component.onCompleted: {
                    open = true
                    presence.enter()
                }
                onLeavingChanged: {
                    if (!leaving)
                        return
                    const gone = () => {
                        slot.open = false
                        dropLater.start()
                    }
                    if (noteCard.going)
                        gone()
                    else
                        presence.leave(gone)
                }
                Timer { id: dropLater; interval: toasts.reflowMs + 30; onTriggered: toasts.drop(slot.tid) }

                Item {
                    width: toasts.implicitWidth
                    height: noteCard.height + 8 + 4
                    Presence {
                        id: presence
                        x: toasts.cardX
                        y: 8
                        width: toasts.cardWidth
                        height: noteCard.height
                        origin: Qt.point(toasts.atEnd ? 1 : 0, 0)
                        lift: Tokens.lift
                        NoteCard {
                            id: noteCard
                            objectName: "toasts.card." + slot.tid
                            width: toasts.cardWidth
                            glass: true
                            edgeWay: toasts.atEnd ? 1 : -1
                            lines: 3
                            note: toasts.cache[slot.tid] ?? null
                            drafts: toasts.drafts
                            onActivate: toasts.handlers.activate(note)
                            onAction: key => toasts.handlers.action(note, key)
                            onCopyCode: toasts.handlers.copyCode(note)
                            onDismiss: toasts.handlers.dismiss(note, noteCard.back)
                            onReplied: text => toasts.handlers.reply(note, text)
                            choosing: toasts.menuFor === slot.tid
                            onChoicesAsked: button => toasts.offerChoices(note, button)
                            onHoveredChanged: toasts.holdNow()
                            onHeightChanged: Qt.callLater(toasts.region)
                        }
                    }
                }
            }
        }
    }

    function anyHovered(): bool {
        for (let i = 0; i < stack.children.length; ++i) {
            const c = stack.children[i].card
            if (c && c.hovered)
                return true
        }
        return false
    }
}
