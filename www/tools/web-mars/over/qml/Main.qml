pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: main

    property var panels: ({})

    function register(name: string, panel: var): void {
        const p = panels
        p[name] = panel
        panels = p
    }

    function dispatch(verb: string, name: string, args: var): void {
        const panel = panels[name]
        if (!panel) {
            Shell.log(`no panel called '${name}' (not ported yet)`)
            return
        }
        if (verb === "toggle")
            panel.toggle(args)
        else if (verb === "open")
            panel.open(args)
        else if (verb === "close")
            panel.close()
    }

    function sendBar(args: var): void {
        const what = args.length ? args[0] : ""
        if (what === "toggle")
            Shell.barVisible = !Shell.barVisible
        else if (what === "show")
            Shell.barVisible = true
        else if (what === "hide")
            Shell.barVisible = false
    }

    property list<QtObject> parts: [
        Instantiator {
            model: Shell.outputs
            delegate: Wallpaper {
                required property string modelData
                output: modelData
            }
        },
        Instantiator {
            model: Shell.outputs
            delegate: Bar {
                required property string modelData
                output: modelData
            }
        },
        Topic {
            name: "ui"
            onEvent: (name, data) => {
                if (Shell.trace)
                    Shell.log(`event ${name} ${JSON.stringify(data)}`)
                const args = (data && data.args) ? data.args : []
                const panel = data ? (data.panel ?? "") : ""
                if (name === "ui.keep_files") {
                    Shell.keepFiles(data.types, data.image, data.mark)
                } else if (name === "ui.drop_files") {
                    Shell.dropFiles(data.types)
                } else if (name === "ui.send") {
                    if (panel === "bar")
                        main.sendBar(args)
                    else if (main.panels[panel] && main.panels[panel].send)
                        main.panels[panel].send(args)
                    else
                        Shell.log(`send ${panel}: not ported yet`)
                } else if (name.startsWith("ui.")) {
                    main.dispatch(name.slice(3), panel, args)
                }
            }
        },
        Connections {
            target: Shell
            function onRequested(verb, panel, args) { main.dispatch(verb, panel, args) }
        },
        Binding {
            target: main
            property: "barShown"
            value: Shell.barVisible && Shell.outputs.length > 0
        },
        PanelSlot { name: "osd"; warm: true; keepsWindow: true; Osd {} },
        PanelSlot { name: "notifications"; warm: true; Notifications {} },
        PanelSlot { name: "launcher"; warm: true; keepsWindow: true; Launcher {} },
        PanelSlot { name: "sound"; Sound {} },
        PanelSlot { name: "calendar"; Calendar {} },
        PanelSlot { name: "bluetooth"; Bluetooth {} },
        PanelSlot { name: "power"; Power {} },
        PanelSlot { name: "wifi"; Wifi {} },
        PanelSlot { name: "vpn"; Vpn {} },
        PanelSlot { name: "devices"; Devices {} },
        PanelSlot { name: "fileops"; FileJobs {} },
        ShelfWhileDragging {},
        PanelSlot { name: "media"; Media {} },
        PanelSlot { name: "clipboard"; Clipboard {} },
        PanelSlot { name: "overview"; warm: true; Overview {} },
        PanelSlot { name: "session"; Session {} },
        Topic {
            name: "hypr.monitors"
            onListChanged: Shell.focusedOutput = list.find(monitor => monitor.focused)?.id ?? ""
        },
        LockScreen {}
    ]

    Component.onCompleted: {
        for (const p of parts)
            if (typeof p.make === "function")
                register(p.name, p)
    }

    property bool barShown: false
    onBarShownChanged: Shell.setShown("bar", barShown)
}
