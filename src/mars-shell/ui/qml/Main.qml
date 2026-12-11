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
        Dock { id: dockPart },
        Instantiator {
            model: Shell.outputs
            delegate: PrivacyCorner {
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
        PanelSlot { name: "emoji"; warm: true; keepsWindow: true; Emoji {} },
        PanelSlot { name: "power"; Power {} },
        PanelSlot { name: "wifi"; Wifi {} },
        PanelSlot { name: "vpn"; Vpn {} },
        PanelSlot { name: "devices"; Devices {} },
        PanelSlot { name: "fileops"; FileJobs {} },
        PanelSlot { name: "privacy"; Privacy {} },
        ShelfWhileDragging {},
        PanelSlot { name: "claude"; Claude {} },
        PanelSlot { name: "claude-popup"; warm: true; ClaudePopup {} },
        PanelSlot { name: "dictate"; warm: true; DictatePill {} },
        PanelSlot { name: "dictation"; Dictation {} },
        PanelSlot { name: "media"; Media {} },
        PanelSlot { name: "inbox"; InboxPeek {} },
        PanelSlot { name: "messages"; InboxWindow {} },
        PanelSlot { name: "inbox-call"; warm: true; CallCard {} },
        PanelSlot { name: "clipboard"; Clipboard {} },
        PanelSlot { name: "lens"; Lens {} },
        PanelSlot { name: "overview"; warm: true; Overview {} },
        PanelSlot { name: "session"; Session {} },
        PanelSlot { id: setupSlot; name: "setup"; Setup {} },
        PanelSlot { name: "welcome"; Welcome {} },
        PanelSlot { id: polkitSlot; name: "polkit"; Polkit {} },
        PanelSlot { id: tripwireSlot; name: "tripwire"; Tripwire {} },
        PanelSlot { id: openWithSlot; name: "openwith"; OpenWith {} },
        PanelSlot { id: pickerSlot; name: "picker"; releaseMs: 0; onReleased: prompts.pickNext(); Picker {} },
        Topic {
            name: "setup"
            property bool wasUp: false
            onChanged: {
                const up = !!data.sheet
                if (up === wasUp)
                    return
                wasUp = up
                if (up)
                    setupSlot.open([])
                else
                    setupSlot.close()
            }
        },
        Topic {
            name: "hypr.monitors"
            onListChanged: Shell.focusedOutput = list.find(monitor => monitor.focused)?.id ?? ""
        },
        LockScreen {},
        Topic {
            id: prompts
            name: "prompts"
            function pickNext(): void {
                const pick = list.find(p => p.kind === "files.pick")
                if (pick && !pickerSlot.made)
                    pickerSlot.open([pick])
            }
            onListChanged: {
                if (list.some(p => p.kind === "auth"))
                    polkitSlot.open([])
                if (list.some(p => p.kind === "group.added"))
                    tripwireSlot.open([])
                if (list.some(p => p.kind === "open.install"))
                    openWithSlot.open([])
                pickNext()
            }
        },
        Instantiator {
            model: Shell.dev ? 1 : 0
            delegate: Drive { main: main }
            onObjectAdded: (index, object) => main.register("hands", object)
        },
        Instantiator {
            model: Shell.dev ? 1 : 0
            delegate: DockStandIn { dock: dockPart }
            onObjectAdded: (index, object) => main.register("dock-sample", object)
        },
        Instantiator {
            model: Shell.gallery ? 1 : 0
            delegate: Gallery {}
            onObjectAdded: (index, object) => main.register("gallery", object)
        }
    ]

    Component.onCompleted: {
        for (const p of parts)
            if (typeof p.make === "function")
                register(p.name, p)
        register("dock", dockPart)
    }

    property bool barShown: false
    onBarShownChanged: Shell.setShown("bar", barShown)
}
