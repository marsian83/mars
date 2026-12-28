pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var throwWindows: windowsTopic.data.throw ?? ({})
    readonly property bool throwOn: !!throwWindows.on
    readonly property bool throwInstalled: !!throwWindows.installed
    readonly property bool throwShown: throwOn && throwInstalled
    readonly property string throwCarry: throwWindows.carry ?? ""
    readonly property real throwCarrySeconds: throwWindows.carry_seconds ?? 0
    readonly property bool focusFollowsPointer: windowsTopic.data.focus_follows_pointer ?? true
    readonly property string spacing: windowsTopic.data.spacing?.choice ?? ""
    readonly property var glass: windowsTopic.data.glass ?? ({})
    readonly property string glassChoice: glass.choice ?? "frosted"
    readonly property bool transparencyReduced: windowsTopic.data.transparency_reduced === true
    readonly property bool customShown: glassPick.shown === "custom"
    readonly property var solidApps: windowsTopic.data.solid_apps ?? []
    readonly property list<string> solidClasses: solidApps.map(app => app.class)
    readonly property var layout: windowsTopic.data.layout ?? ({})
    readonly property string layoutChoice: layout.choice ?? ""
    readonly property bool floatInstalled: !!layout.float_installed
    readonly property bool floatMissing: windowsTopic.ready && !floatInstalled
    readonly property var glassSentences: ({
        solid: page.transparencyReduced ? "Reduce transparency is on. Another look turns it off." : "Nothing shows through.",
        frosted: "Soft and calm. The default.",
        clear: "Like glass: sharp behind, darker, lit at the edges.",
        custom: "Set each part yourself."
    })
    readonly property var switcherSentences: ({
        dock: "A dock of windows, the picked one above it.",
        orbit: "The picked window, the others around it.",
        pictures: "Every window side by side.",
        none: "Straight to the next window."
    })
    readonly property var presetLook: glassPick.shown === "custom" ? glass : glass.presets?.[glassPick.shown] ?? glass
    readonly property var scene: ({
        layout: layoutPick.shown,
        spacing: spacingPick.shown,
        corners: cornersPick.shown,
        newWindow: newWindowPick.shown,
        focusedColumn: columnPick.shown,
        look: presetLook,
        solidNames: solidApps.map(app => app.name)
    })
    readonly property string solidCount: solidApps.length === 0 ? "None" : `${solidApps.length} ${solidApps.length === 1 ? "app" : "apps"}`
    property var cycleWidthKeys: []
    property var solidKeys: []
    readonly property bool coreConnected: Core.connected

    function set(change: var, then: var): void {
        run("windows.set", change, then)
    }
    function choose(pick: HeldPick, field: string, key: string): void {
        pick.choose(key, (value, done) => page.set({ [field]: value }, done))
    }
    function setSolidApps(apps: list<string>): void {
        set({ solid_apps: apps }, null)
    }
    function readKeys(): void {
        if (!coreConnected)
            return
        run("hypr.bindings", {}, (ok, reply) => {
            if (!ok)
                return
            for (const group of reply.groups)
                for (const binding of group.bindings)
                    page.showKeys(binding)
        })
    }
    function showKeys(binding: var): void {
        const combos = binding.state === "off" || binding.state === "taken" ? [] : binding.combos.slice(0, 1)
        if (binding.id === "window.cycle-width")
            cycleWidthKeys = combos
        else if (binding.id === "window.transparency")
            solidKeys = combos
    }
    function offerApps(item: Item): void {
        run("windows.open_apps", {}, (ok, reply) => {
            if (!ok)
                return
            const open = reply.apps ?? []
            const offered = reply.full
                ? [["The list is full. Remove an app first.", null, "disabled"]]
                : open.length > 0
                ? open.map(app => [app.name, () => page.setSolidApps(page.solidClasses.concat([app.class]))])
                : [["No other apps are open", null, "disabled"]]
            menu.under(item, offered, "")
        })
    }

    HeldPick { id: layoutPick; inEffect: page.layoutChoice }
    HeldPick { id: newWindowPick; inEffect: page.layout.tiling_new_window ?? "" }
    HeldPick { id: columnPick; inEffect: page.layout.scrolling_focus ?? "" }
    HeldPick { id: spacingPick; inEffect: page.spacing }
    HeldPick { id: glassPick; inEffect: page.glassChoice }
    HeldPick { id: switcherPick; inEffect: windowsTopic.data.switcher ?? "" }
    HeldPick { id: cornersPick; inEffect: Tokens.corners.level ?? "default" }

    Topic { id: windowsTopic; name: "windows" }
    Topic { id: wallpaperTopic; name: "wallpaper" }
    aside: Menu { id: menu }
    Component.onCompleted: readKeys()
    onCoreConnectedChanged: readKeys()
    onVisibleChanged: if (visible) readKeys()

    SettingsGroup {
        Item {
            id: deskCard
            readonly property bool beside: width - deskBox.width >= Tokens.deskPicksLeast
            width: parent.width
            height: beside ? Math.max(deskBox.height, picks.height) : deskBox.height + picks.height

            Item {
                id: deskBox
                x: deskCard.beside ? 0 : (deskCard.width - width) / 2
                width: desk.width + 2 * Tokens.settingsCardPad
                height: desk.height + 2 * Tokens.settingsCardPad
                WindowsDesk {
                    id: desk
                    x: Tokens.settingsCardPad
                    y: Tokens.settingsCardPad
                    width: Math.min(Tokens.deskWidth, deskCard.width - 2 * Tokens.settingsCardPad)
                    wallpaper: wallpaperTopic.data
                    scene: page.scene
                }
            }
            Column {
                id: picks
                x: deskCard.beside ? deskBox.width : 0
                y: deskCard.beside ? (deskCard.height - height) / 2 : deskBox.height
                width: deskCard.width - x
                SettingsRow {
                    title: "Layout"
                    sub: layoutPick.shown === "floating" && page.floatMissing ? "The mars-float plugin isn't loaded in Hyprland, so windows stay tiled." : ""
                    trail: Component {
                        Segmented {
                            choices: [{ key: "tiling", name: "Tiling" }, { key: "scrolling", name: "Scrolling" }, { key: "floating", name: "Floating" }]
                            chosen: layoutPick.shown
                            onPicked: key => page.choose(layoutPick, "layout", key)
                        }
                    }
                }
                SettingsRow {
                    title: "Spacing"
                    trail: Component {
                        Segmented {
                            choices: [{ key: "none", name: "None" }, { key: "compact", name: "Compact" }, { key: "roomy", name: "Roomy" }]
                            chosen: spacingPick.shown
                            onPicked: key => page.choose(spacingPick, "spacing", key)
                        }
                    }
                }
                SettingsRow {
                    title: "Corners"
                    trail: Component {
                        Segmented {
                            objectName: "settings.corners"
                            choices: [{ key: "sharp", name: "Sharp" }, { key: "default", name: "Default" }, { key: "rounder", name: "Rounder" }]
                            chosen: cornersPick.shown
                            onPicked: key => cornersPick.choose(key, (level, done) => page.run("corners.level", { level: level }, done))
                        }
                    }
                }
            }
        }
    }

    Header { text: "How they sit" }
    SettingsGroup {
        SettingsRow {
            visible: layoutPick.shown === "tiling"
            title: "New window opens"
            sub: "A split stays the way it was made; windows never rearrange on their own."
            trail: Component {
                Segmented {
                    choices: [{ key: "after", name: "Right or below" }, { key: "before", name: "Left or above" }]
                    chosen: newWindowPick.shown
                    onPicked: key => page.choose(newWindowPick, "tiling_new_window", key)
                }
            }
        }
        SettingsRow {
            visible: layoutPick.shown === "scrolling"
            title: "Focused column"
            trail: Component {
                Segmented {
                    choices: [{ key: "fit", name: "Fully in view" }, { key: "centre", name: "Centred" }]
                    chosen: columnPick.shown
                    onPicked: key => page.choose(columnPick, "scrolling_focus", key)
                }
            }
        }
        SettingsRow {
            visible: layoutPick.shown === "scrolling" && page.cycleWidthKeys.length > 0
            title: "Change a column's width"
            sub: "Each press steps to the next width: a third, half, two thirds or the whole screen."
            trail: Component {
                KeyCombos {
                    combos: page.cycleWidthKeys
                }
            }
        }
        SettingsRow {
            visible: layoutPick.shown === "floating" && (page.floatInstalled || !windowsTopic.ready)
            title: "Snap to edges when dragged"
            sub: "A window lines up with the screen's edges and with other windows."
            trail: Component {
                Switch {
                    checked: page.layout.floating_snap ?? true
                    act: (on, done) => page.set({ floating_snap: on }, done)
                }
            }
        }
        SettingsRow {
            visible: layoutPick.shown === "floating" && (page.floatInstalled || !windowsTopic.ready)
            title: "Minimize, maximize or close"
            sub: "Hold Super and the buttons show in the corner of the window you point at."
            titleTrail: Component {
                InfoMark {
                    heading: "Window buttons"
                    text: "Hold Super, then click a button in the window's corner. Let go and they are gone."
                    demo: Component { ShortcutDemo { binding: ({ combos: [], demo: "window-buttons" }); inputs: false } }
                }
            }
            trail: Component { KeyCombos { combos: [["Super"]] } }
        }
        SettingsRow {
            title: "Focus follows the pointer"
            sub: page.focusFollowsPointer ? "Moving the pointer onto a window focuses it." : "A window takes focus when you click it."
            trail: Component {
                Switch {
                    checked: page.focusFollowsPointer
                    act: (on, done) => page.set({ focus_follows_pointer: on }, done)
                }
            }
        }
    }

    Header { text: "How they look" }
    SettingsGroup {
        SettingsRow {
            title: "Glass"
            sub: page.glassSentences[glassPick.shown] ?? ""
            trail: Component {
                Segmented {
                    choices: [{ key: "solid", name: "Solid" }, { key: "frosted", name: "Frosted" }, { key: "clear", name: "Clear" }, { key: "custom", name: "Custom" }]
                    chosen: glassPick.shown
                    onPicked: key => page.choose(glassPick, "glass", key)
                }
            }
        }
        SettingsRow {
            revealed: true
            visible: page.customShown
            title: "Custom glass"
            sub: "Opacity, blur, darkening, edges"
            chevron: true
            clickable: true
            onClicked: page.enter("custom")
        }
        SettingsRow {
            visible: cornersPick.shown === "sharp"
            title: "Square corners on websites"
            sub: "Pages in the browser lose their rounded corners too, avatars and switches included."
            trail: Component {
                Switch {
                    objectName: "settings.corners.websites"
                    checked: Tokens.corners.websites ?? false
                    act: (on, done) => page.run("corners.websites", { websites: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Always solid"
            sub: "Apps that never show the desk through"
            value: page.solidCount
            chevron: true
            clickable: true
            titleTrail: Component {
                InfoMark {
                    heading: "Always solid"
                    text: "Some apps, like video players, are hard to watch with the desk showing through. Apps in this list keep a solid background whatever the glass setting is."
                }
            }
            onClicked: page.enter("solid")
        }
    }

    Header { text: "Switching between them" }
    SettingsGroup {
        SettingsRow {
            title: "Switch with Alt + Tab"
            sub: page.switcherSentences[switcherPick.shown] ?? ""
            trail: Component {
                Segmented {
                    objectName: "settings.switcher"
                    choices: [{ key: "dock", name: "Dock" }, { key: "orbit", name: "Orbit" }, { key: "pictures", name: "Pictures" }, { key: "none", name: "None" }]
                        .map(choice => Object.assign(choice, { says: page.switcherSentences[choice.key] }))
                    preview: Component { SwitcherDemo {} }
                    chosen: switcherPick.shown
                    onPicked: key => page.choose(switcherPick, "switcher", key)
                }
            }
        }
    }

    Header { text: "How they move" }
    SettingsGroup {
        SettingsRow {
            title: "Throw windows"
            sub: page.throwInstalled || !windowsTopic.ready ? "" : "The mars-fling2snap plugin isn't loaded in Hyprland."
            titleTrail: Component {
                InfoMark {
                    heading: "Throw windows"
                    text: "Let go of a floating window mid-move and it glides on."
                    demo: Component { ThrowDemo { carry: page.throwCarrySeconds } }
                }
            }
            enabled: page.throwInstalled
            trail: Component {
                Switch {
                    checked: page.throwOn
                    act: (on, done) => page.set({ throw: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Distance"
            visible: page.throwShown
            trail: Component {
                Segmented {
                    choices: [{ key: "short", name: "Short" }, { key: "medium", name: "Medium" }, { key: "far", name: "Far" }]
                    chosen: page.throwCarry
                    act: (key, done) => page.set({ throw_carry: key }, done)
                }
            }
        }
    }

    subpages: [
        CustomGlassPage {
            wallpaper: wallpaperTopic.data
            scene: page.scene
            glass: page.glass
            set: page.set
        },
        SolidAppsPage {
            apps: page.solidApps
            change: page.setSolidApps
            offer: page.offerApps
            toggleKeys: page.solidKeys
        }
    ]
}
