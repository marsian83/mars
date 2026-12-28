pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: standIn

    required property Dock dock
    readonly property var surfaces: dock.surfaces
    readonly property var sample: ({
        shown: true,
        apps: [
            { id: "com.marslinux.files", name: "Files", icon: "com.marslinux.files", pinned: true, windows: [
                { address: "0xa1", title: "Documents", minimized: false, focused: false, stable_id: "a1", w: 1100, h: 700 }] },
            { id: "zen", name: "Zen Browser", icon: "zen-browser", pinned: true, windows: [
                { address: "0xb1", title: "Alice's reading list", minimized: false, focused: true, stable_id: "b1", w: 1400, h: 900 },
                { address: "0xb2", title: "Bob's recipes", minimized: true, focused: false, stable_id: "b2", w: 1400, h: 900 }] },
            { id: "com.mitchellh.ghostty", name: "Ghostty", icon: "com.mitchellh.ghostty", pinned: true, windows: [] },
            { id: "com.marslinux.store", name: "Store", icon: "com.marslinux.store", pinned: true, windows: [] },
            { id: "com.marslinux.settings", name: "Settings", icon: "com.marslinux.settings", pinned: true, windows: [] },
            { id: "org.gnome.TextEditor", name: "Text Editor", icon: "org.gnome.TextEditor", pinned: false, windows: [
                { address: "0xc1", title: "Charlie's notes.txt", minimized: false, focused: false, stable_id: "c1", w: 800, h: 900 },
                { address: "0xc2", title: "todo.txt", minimized: false, focused: false, stable_id: "c2", w: 800, h: 900 },
                { address: "0xc3", title: "a very long window title that has to be cut somewhere along the way", minimized: true, focused: false, stable_id: "c3", w: 800, h: 900 }] }
        ]
    })

    property int openedBehind: 0

    function openBehind(id: string): void {
        const shown = dock.standIn ?? sample
        const name = `d${++openedBehind}`
        const window = { address: `0x${name}`, title: "Opened behind", minimized: false, focused: false, waiting: true, stable_id: name, w: 1100, h: 700 }
        dock.standIn = Object.assign({}, shown, { apps: shown.apps.map(app =>
            app.id === id ? Object.assign({}, app, { windows: app.windows.concat([window]) }) : app) })
    }
    function open(args: var): void {
        if (args.length === 2 && args[0] === "behind") {
            openBehind(args[1])
            return
        }
        dock.standIn = args.length && args[0] === "few" ? Object.assign({}, sample, { apps: sample.apps.slice(0, 3) }) : sample
    }
    function toggle(args: var): void {
        if (dock.standIn)
            close()
        else
            open(args)
    }
    function close(): void {
        dock.standIn = null
    }
}
