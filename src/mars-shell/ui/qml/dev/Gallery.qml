pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: gallery
    name: "gallery"
    output: Shell.pinnedOutput
    onAgain: words => send(words)

    property Detach detach: Detach { popover: gallery }

    function fieldNamed(n: string): var {
        if (n === "active") {
            const item = gallery.window ? gallery.window.activeFocusItem : null
            Shell.log(`gallery: the keyboard is at ${item}`)
            return item
        }
        const f = ({ hero: controls.hero, search: controls.search, field: controls.plainField, password: controls.password,
                     multi: controls.multi, inline: inlineEdit.field, under: controls.under })[n || "search"]
        return f ? f.input : null
    }

    function send(args: var): void {
        const w = args.length ? args[0] : ""
        const a1 = args.length > 1 ? args[1] : ""
        const a2 = args.length > 2 ? args[2] : ""
        const a3 = args.length > 3 ? args[3] : ""
        if (w === "focus") { fieldNamed(a1).forceActiveFocus(); return }
        if (w === "type") { Hands.type(fieldNamed(a2), a1); return }
        if (w === "key") { Hands.key(fieldNamed(a3), a1, a2); return }
        if (w === "preedit") { Hands.preedit(fieldNamed(a2), a1); return }
        if (w === "commit") { Hands.commit(fieldNamed(a2), a1); return }
        if (w === "select") { fieldNamed(a1).selectAll(); return }
        if (w === "active") {
            const target = gallery.window ? gallery.window.activeFocusItem : null
            Shell.log(`gallery: typing at ${target}`)
            Hands.type(target, a1)
            return
        }
        if (w === "edit") { inlineEdit.begin("hunter22"); return }
        if (w === "save") { Hands.key(inlineEdit.field.input, "Return"); return }
        if (w === "cancel") { Hands.key(inlineEdit.field.input, "Escape"); return }
        if (w === "popin") { popIn.gapMs = Number(a1) || 16; popIn.run(); return }
        if (w === "slider") { controls.volume.value = Number(a1); return }
        if (w === "switch") { controls.sw1.checked = !controls.sw1.checked; return }
        if (w === "drag") {
            const c = presence.body.mapToItem(null, presence.width / 2, 20)
            detach.begin(c.x, c.y)
            const dx = Number(a1), dy = Number(a2)
            for (let i = 1; i <= 10; ++i)
                detach.update(c.x + dx * i / 10, c.y + dy * i / 10)
            detach.end()
            return
        }
        if (w === "swaps") {
            swaps.slow = a1 === "slow"
            swaps.sent = a2 === "sent"
            swaps.turned = !swaps.turned
            return
        }
        if (w === "app") { appWin.toggle(); return }
        if (w === "click" || w === "hold") {
            const item = ({ volume: controls.volume, marks: controls.marksSlider, sw1: controls.sw1, sw2: controls.sw2, forget: controls.forget,
                            connect: controls.connectButton, tile: controls.saverTile, card: controls, password: controls.password,
                            row: controls.passRow, shift: controls.shiftKey })[a1] ?? fieldNamed(a1)
            if (!item) return
            const x = args.length > 3 ? Number(args[2]) : item.width / 2
            const y = args.length > 3 ? Number(args[3]) : item.height / 2
            if (w === "click") Hands.click(item, x, y)
            else Hands.drag(item, x, y, Number(args[4] ?? 0), Number(args[5] ?? 0), 12)
            return
        }
        if (w === "appclose") { Hands.closeWindow(appWin.window); return }
        if (w === "menukeys") {
            controls.under.focusField()
            menu.popup(controls.under, controls.under.width / 2, 0,
                       [["Reply", () => controls.under.focusField()], ["Copy", () => Shell.log("menu: copy")]], "")
            return
        }
        if (w === "choose") { menu.chooseAt(0); return }
        if (Shell.trace)
            Shell.log(`gallery: ${w}`)
        if (w === "menu")
            menu.popup(showcase.menuAnchor, showcase.menuAnchor.width / 2, showcase.menuAnchor.height,
                       [[[Tokens.glyphSettings, "Settings", "3"], () => Shell.log("menu: settings")],
                        ["Pin", () => Shell.log("menu: pin"), "current"], null,
                        ["Delete…", ["Delete this message?", [["Delete", () => Shell.log("menu: delete"), "danger"]]]]], "")
        else if (w === "finish")
            showcase.dots.finish(true)
        else if (w === "fail")
            showcase.dots.finish(false)
        else if (w === "reset")
            showcase.dots.reset()
        else if (w === "pop")
            showcase.popGlyph.nudge.pop(0.72)
        else if (w === "grow")
            showcase.grow.open = !showcase.grow.open
        else if (w === "sheet")
            sheet.toggle([])
        else if (w === "lightbox")
            lightbox.isOpen ? lightbox.close() : lightbox.open(showcase.qr)
        else if (w === "swipe")
            showcase.swipeCard.letGoDemo()
    }

    Row {
        spacing: 12
        GalleryShowcase { id: showcase }
        GalleryControls {
            id: controls
            onPasswordEditAsked: value => inlineEdit.begin(value)
        }
        GallerySwaps { id: swaps }
    }

    InlineEdit {
        id: inlineEdit
        row: controls.passRow
        mono: true
        commit: t => t.length >= 8 ? "" : "At least 8"
        onFailed: why => Shell.log(`inline: ${why}`)
        onDone: Shell.log("inline: done")
    }
    PopIn { id: popIn; row: controls.reactions }

    AppWindow {
        id: appWin
        name: "gallery-app"
        title: "Gallery"
        implicitWidth: 520
        implicitHeight: 420
        Column {
            x: 20
            y: 20
            width: 480
            spacing: 10
            Header { text: "An app window"; first: true }
            Group {
                width: parent.width
                SettingsRow { title: "Ground"; value: "glass, blurred by Hyprland" }
                SettingsRow { title: "Title bar"; value: "none (Hyprland's frame)" }
            }
            Field { kind: "search"; width: parent.width; placeholder: "Search" }
            Button { kind: "primary"; text: "Close"; onClicked: appWin.close() }
        }
    }

    Menu { id: menu }

    Sheet {
        id: sheet
        name: "gallery-sheet"
        Glass {
            padded: true
            width: 300
            height: 120
            Txt { anchors.centerIn: parent; text: "A frosted sheet"; size: Tokens.headline }
        }
    }

    Lightbox {
        id: lightbox
        bright: false
        hero: big
        RoundedBox { id: big; Concentric.minimum: Tokens.control; width: 360; height: 360; color: Theme.fg }
        Txt { text: "Point a phone at it"; anchors.horizontalCenter: parent.horizontalCenter }
    }
}
