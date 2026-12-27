pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: desktop

    required property var main

    Component.onCompleted: {
        for (const p of parts)
            if (typeof p.make === "function")
                main.register(p.name, p)
        main.register("dock", dockPart)
    }

    property list<QtObject> parts: [
        Dock { id: dockPart },
        Instantiator {
            model: Shell.outputs
            delegate: PrivacyCorner {
                required property string modelData
                output: modelData
            }
        },
        PanelSlot { id: switcherSlot; name: "switcher"; Switcher { dock: dockPart } },
        Topic {
            name: Core.catalog.indexOf("switcher") >= 0 ? "switcher" : ""
            onChanged: {
                if (data.open || switcherSlot.isOpen)
                    switcherSlot.send(data)
            }
        },
        PanelSlot { name: "emoji"; warm: true; keepsWindow: true; Emoji {} },
        FlashScreens {},
        PanelSlot { name: "privacy"; Privacy {} },
        PanelSlot { name: "dictate"; warm: true; DictatePill {} },
        PanelSlot { name: "dictation"; Dictation {} },
        PanelSlot { name: "inbox"; InboxPeek {} },
        PanelSlot { name: "messages"; InboxWindow {} },
        PanelSlot { name: "inbox-call"; warm: true; CallCard {} },
        PanelSlot { name: "bluetooth-nearby"; warm: true; NearbyCard {} },
        PanelSlot { name: "call-ask"; CallAsk {} },
        PanelSlot { name: "lens"; Lens {} },
        PanelSlot { id: setupSlot; name: "setup"; Setup {} },
        PanelSlot { name: "welcome"; Welcome {} },
        PanelSlot { id: polkitSlot; name: "polkit"; Polkit {} },
        PanelSlot { id: tripwireSlot; name: "tripwire"; Tripwire {} },
        PanelSlot { id: openWithSlot; name: "openwith"; OpenWith {} },
        PanelSlot { id: shareSlot; name: "share"; SharePicker {} },
        Topic { id: extensions; name: "ext" },
        Instantiator {
            model: (extensions.data.installed ?? []).filter(extension => extension.on === true).reduce((parts, extension) => parts.concat(extension.parts ?? []), []).filter(part => part.layer === "panel" || part.layer === "card")
            delegate: PanelSlot {
                required property var modelData
                name: modelData.surface
                warm: modelData.layer === "card"
                source: Shell.fileUrl(modelData.file)
            }
            onObjectAdded: (index, object) => desktop.main.register(object.name, object)
            onObjectRemoved: (index, object) => desktop.main.unregister(object.name, object)
        },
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
                if (list.some(p => p.kind === "share"))
                    shareSlot.open([])
                pickNext()
            }
        },
        Instantiator {
            model: Shell.dev ? 1 : 0
            delegate: Drive { main: desktop.main }
            onObjectAdded: (index, object) => desktop.main.register("hands", object)
        },
        Instantiator {
            model: Shell.dev ? 1 : 0
            delegate: DockStandIn { dock: dockPart }
            onObjectAdded: (index, object) => desktop.main.register("dock-sample", object)
        },
        Instantiator {
            model: Shell.gallery ? 1 : 0
            delegate: Gallery {}
            onObjectAdded: (index, object) => desktop.main.register("gallery", object)
        }
    ]
}
