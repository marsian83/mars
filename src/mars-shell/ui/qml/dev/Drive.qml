pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: drive
    required property var main

    function roots(): var {
        const out = []
        for (const name in main.panels) {
            const p = main.panels[name]
            if (p && p.contentItem)
                out.push(whole(p))
            if (p && p.surfaces)
                for (const s of p.surfaces)
                    if (s && s.contentItem)
                        out.push(whole(s))
        }
        return out
    }

    function whole(surface: var): Item {
        return surface.window?.contentItem ?? surface.contentItem
    }

    function search(item: Item, name: string): Item {
        if (!item)
            return null
        if (item.objectName === name && item.visible)
            return item
        for (let i = 0; i < item.children.length; ++i) {
            const f = search(item.children[i], name)
            if (f)
                return f
        }
        return null
    }

    function find(name: string): Item {
        if (name.startsWith("@")) {
            const p = main.panels[name.slice(1)]
            const w = p ? p.window : null
            return w ? (w.activeFocusItem ?? w.contentItem) : null
        }
        for (const r of roots()) {
            const f = search(r, name)
            if (f)
                return f
        }
        Shell.log(`hands: nothing called '${name}' on screen`)
        return null
    }

    function bench(item: Item, panel: string, ms: int, queries: var): void {
        const steps = []
        for (const q of queries) {
            for (const ch of q)
                steps.push(ch)
            for (let i = 0; i < q.length; ++i)
                steps.push("\b")
        }
        const slot = main.panels[panel]
        const t = Qt.createQmlObject("import QtQuick; Timer { repeat: true }", drive)
        t.interval = ms
        let i = 0
        t.triggered.connect(() => {
            if (i >= steps.length) {
                t.stop()
                t.destroy()
                Shell.log("timing hands done")
                return
            }
            const s = steps[i++]
            const at = Shell.now()
            if (s === "\b")
                Hands.key(item.input ?? item, "Backspace", "")
            else
                Hands.type(item.input ?? item, s)
            const p = slot && slot.object ? slot.object : slot
            Shell.log(`timing hands key ${at.toFixed(6)} ${p ? p.gen : -1}`)
        })
        t.start()
    }

    function track(item: Item, name: string, ms: int): void {
        const flick = item.flickable ?? item
        const window = item.Window.window
        const until = Shell.now() + ms / 1000
        const report = () => {
            const at = Shell.now()
            const band = flick.mapToItem(item, 0, 0).y - flick.y
            Shell.log(`hands: track ${name} ${at.toFixed(4)} ${flick.contentY.toFixed(2)} ${band.toFixed(2)} ${flick.originY.toFixed(2)} ${flick.contentHeight.toFixed(0)}`)
            if (at > until)
                window.afterAnimating.disconnect(report)
        }
        window.afterAnimating.connect(report)
    }

    function clip(item: Item, folder: string, ms: int): void {
        const until = Shell.now() + ms / 1000
        let frame = 0
        const grab = () => {
            const at = Shell.now()
            item.grabToImage(result => {
                result.saveToFile(`${folder}/${String(frame).padStart(5, "0")}.jpg`)
                Shell.log(`hands: clip frame ${frame} ${at.toFixed(4)}`)
                frame++
                if (at < until)
                    grab()
                else
                    Shell.log(`hands: clip done ${folder}`)
            })
        }
        grab()
    }

    function toggle(a: var): void { open(a) }
    function close(): void {}
    function open(args: var): void {
        const a = Array.from(args ?? [])
        const verb = a[0] ?? ""
        if (verb === "call") {
            const slot = main.panels[a[1]]
            const p = slot && slot.target ? slot.target() : slot
            if (!p || typeof p[a[2]] !== "function") {
                Shell.log(`hands: no ${a[1]}.${a[2]}()`)
                return
            }
            const rest = a.slice(3).map(w => { try { return JSON.parse(w) } catch (e) { return w } })
            p[a[2]](...rest)
            return
        }
        const item = find(a[1] ?? "")
        if (!item)
            return
        if (verb === "track") {
            track(item, a[1], Number(a[2] ?? 3000))
            return
        }
        if (verb === "clip") {
            clip(item, a[2], Number(a[3] ?? 2000))
            return
        }
        if (verb === "typebench") {
            bench(item, a[2], Number(a[3] ?? 120), (a[4] ?? "").split("|"))
            return
        }
        const n = i => Number(a[i])
        const px = a.length > 3 ? n(2) : item.width / 2
        const py = a.length > 3 ? n(3) : item.height / 2
        if (verb === "click") Hands.click(item, px, py)
        else if (verb === "rclick") Hands.press(item, px, py, "right", "")
        else if (verb === "ctrlclick") Hands.press(item, px, py, "", "ctrl")
        else if (verb === "shiftclick") Hands.press(item, px, py, "", "shift")
        else if (verb === "long") Hands.press(item, item.width / 2, item.height / 2, "", "", Number(a[2] ?? 700))
        else if (verb === "hover") Hands.hover(item, px, py)
        else if (verb === "leave") Hands.leave(item)
        else if (verb === "drag") Hands.drag(item, n(2), n(3), n(4), n(5), Number(a[6] ?? 12), Number(a[7] ?? 0), Number(a[8] ?? 0))
        else if (verb === "wheel") Hands.wheel(item, item.width / 2, item.height / 2, Number(a[2] ?? 1))
        else if (verb === "scroll") Hands.scroll(item, item.width / 2, item.height / 2, n(2), n(3), Number(a[4] ?? 10), Number(a[5] ?? 8))
        else if (verb === "pinch") Hands.pinch(item, item.width / 2, item.height / 2, n(2), Number(a[3] ?? 10), Number(a[4] ?? 8))
        else if (verb === "type") Hands.type(item.input ?? item, a.slice(2).join(" "))
        else if (verb === "key") Hands.key(item.input ?? item, a[2], a[3] ?? "")
        else if (verb === "focus") item.forceActiveFocus()
        else if (verb === "shot") item.grabToImage(result => result.saveToFile(a[2]))
        else if (verb === "find") {
            const p = item.mapToItem(null, 0, 0)
            Shell.log(`hands: ${a[1]} at ${p.x},${p.y} ${item.width}x${item.height}`)
        } else Shell.log(`hands: no verb '${verb}'`)
    }
}
