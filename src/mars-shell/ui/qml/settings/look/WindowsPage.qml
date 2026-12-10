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
    readonly property bool customShown: glassChoice === "custom"
    readonly property var solidApps: windowsTopic.data.solid_apps ?? []
    readonly property list<string> solidClasses: solidApps.map(app => app.class)
    readonly property var layout: windowsTopic.data.layout ?? ({})
    readonly property string layoutChoice: layout.choice ?? ""
    readonly property bool floatInstalled: !!layout.float_installed
    readonly property var layoutSentences: ({
        tiling: "Windows share the screen. A new one splits the space.",
        scrolling: "Windows sit in a row that runs past the screen. A new one opens at half its width.",
        floating: floatInstalled || !windowsTopic.ready
            ? "Windows overlap. An app reopens where its window last was; a new one opens in the middle."
            : "The mars-float plugin isn't loaded in Hyprland, so windows stay tiled."
    })
    property var cycleWidthKeys: []
    readonly property bool coreConnected: Core.connected

    function set(change: var, then: var): void {
        run("windows.set", change, then)
    }
    function percent(value: real): string {
        return `${value}%`
    }
    function setSolidApps(apps: list<string>): void {
        set({ solid_apps: apps }, null)
    }
    function readCycleWidthKeys(): void {
        if (!coreConnected)
            return
        run("hypr.bindings", {}, (ok, reply) => {
            if (!ok)
                return
            for (const group of reply.groups)
                for (const binding of group.bindings)
                    if (binding.id === "window.cycle-width")
                        page.cycleWidthKeys = binding.state === "off" || binding.state === "taken" ? [] : binding.combos.slice(0, 1)
        })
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

    Topic { id: windowsTopic; name: "windows" }
    Topic { id: wallpaperTopic; name: "wallpaper" }
    aside: Menu { id: menu }
    Component.onCompleted: readCycleWidthKeys()
    onCoreConnectedChanged: readCycleWidthKeys()
    onVisibleChanged: if (visible) readCycleWidthKeys()

    SettingsGroup {
        SettingsRow {
            title: "Layout"
            sub: page.layoutSentences[page.layoutChoice] ?? ""
            fitsTrail: true
            trail: Component {
                LayoutChoices {
                    wallpaper: wallpaperTopic.data
                    look: page.glass
                    chosen: page.layoutChoice
                    act: (key, done) => page.set({ layout: key }, done)
                }
            }
        }
        SettingsRow {
            nested: true
            visible: page.layoutChoice === "tiling"
            title: "New window opens"
            sub: "A split stays the way it was made; windows never rearrange on their own."
            trail: Component {
                PillRow {
                    choices: [{ key: "after", name: "Right or below" }, { key: "before", name: "Left or above" }]
                    chosen: page.layout.tiling_new_window ?? ""
                    act: (key, done) => page.set({ tiling_new_window: key }, done)
                }
            }
        }
        SettingsRow {
            nested: true
            visible: page.layoutChoice === "scrolling"
            title: "Focused column"
            trail: Component {
                PillRow {
                    choices: [{ key: "fit", name: "Fully in view" }, { key: "centre", name: "Centred" }]
                    chosen: page.layout.scrolling_focus ?? ""
                    act: (key, done) => page.set({ scrolling_focus: key }, done)
                }
            }
        }
        SettingsRow {
            nested: true
            visible: page.layoutChoice === "scrolling" && page.cycleWidthKeys.length > 0
            title: "Change a column's width"
            sub: "Each press steps to the next width: a third, half, two thirds or the whole screen."
            trail: Component {
                KeyCombos {
                    combos: page.cycleWidthKeys
                }
            }
        }
        SettingsRow {
            nested: true
            visible: page.layoutChoice === "floating" && (page.floatInstalled || !windowsTopic.ready)
            title: "Snap to edges when dragged"
            sub: "A window lines up with the screen's edges and with other windows."
            trail: Component {
                Switch {
                    checked: page.layout.floating_snap ?? true
                    act: (on, done) => page.set({ floating_snap: on }, done)
                }
            }
        }
    }
    Gap {}
    SettingsGroup {
        GlassRow {
            wallpaper: wallpaperTopic.data
            presets: page.glass.presets ?? ({})
            chosen: page.glassChoice
            act: (key, done) => page.set({ glass: key }, done)
        }
        SliderRow {
            id: focusedRow
            nested: true
            visible: page.customShown
            title: "Focused window"
            from: 50
            to: 100
            step: 1
            position: page.glass.focused ?? 0
            value: page.percent(focusedRow.snappedValue)
            settle: (value, done) => page.set({ glass_focused: value }, done)
        }
        SliderRow {
            id: othersRow
            nested: true
            visible: page.customShown
            title: "Other windows"
            from: 40
            to: 100
            step: 1
            position: page.glass.others ?? 0
            value: page.percent(othersRow.snappedValue)
            settle: (value, done) => page.set({ glass_others: value }, done)
        }
        SliderRow {
            id: blurRow
            nested: true
            visible: page.customShown
            title: "Blur"
            from: 0
            to: 100
            step: 1
            position: page.glass.blur ?? 0
            value: blurRow.snappedValue > 0 ? page.percent(blurRow.snappedValue) : "Off"
            settle: (value, done) => page.set({ glass_blur: value }, done)
        }
        SliderRow {
            id: darkenRow
            nested: true
            visible: page.customShown
            title: "Darken behind"
            from: 0
            to: 60
            step: 1
            position: page.glass.darken ?? 0
            value: page.percent(darkenRow.snappedValue)
            settle: (value, done) => page.set({ glass_darken: value }, done)
        }
        SliderRow {
            id: bendRow
            nested: true
            visible: page.customShown && !!page.glass.bend_installed
            title: "Bend at edges"
            from: 0
            to: 100
            step: 1
            position: page.glass.bend ?? 0
            value: page.percent(bendRow.snappedValue)
            settle: (value, done) => page.set({ glass_bend: value }, done)
        }
        SettingsRow {
            nested: true
            visible: page.customShown
            title: "Light on edges"
            trail: Component {
                Switch {
                    checked: !!page.glass.rim
                    act: (on, done) => page.set({ glass_rim: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Spacing"
            sub: "Room around and between windows"
            trail: Component {
                PillRow {
                    choices: [{ key: "none", name: "None" }, { key: "compact", name: "Compact" }, { key: "roomy", name: "Roomy" }]
                    chosen: page.spacing
                    act: (key, done) => page.set({ spacing: key }, done)
                }
            }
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
        SettingsRow {
            title: "Throw windows"
            sub: page.throwInstalled || !windowsTopic.ready
                ? "Let go of a floating window mid-move and it glides on; thrown at an edge, it stays there."
                : "The mars-fling2snap plugin isn't loaded in Hyprland."
            enabled: page.throwInstalled
            trail: Component {
                Switch {
                    checked: page.throwOn
                    act: (on, done) => page.set({ throw: on }, done)
                }
            }
        }
        SettingsRow {
            nested: true
            title: "How far a throw carries"
            visible: page.throwShown
            trail: Component {
                PillRow {
                    choices: [{ key: "short", name: "Short" }, { key: "medium", name: "Medium" }, { key: "far", name: "Far" }]
                    chosen: page.throwCarry
                    act: (key, done) => page.set({ throw_carry: key }, done)
                }
            }
            below: page.throwShown ? throwDemo : null
        }
    }
    Gap {}
    CornersRow {
        run: page.run
    }

    Header { text: "Always solid" }
    SettingsGroup {
        Repeater {
            model: page.solidApps
            SettingsRow {
                id: appRow
                required property var modelData
                title: appRow.modelData.name
                iconNames: appRow.modelData.icon !== "" ? [appRow.modelData.icon] : null
                lead: Tokens.glyphApps
                trail: Component {
                    Button {
                        text: "Remove"
                        filled: true
                        onClicked: page.setSolidApps(page.solidClasses.filter(app => app !== appRow.modelData.class))
                    }
                }
            }
        }
        SettingsRow {
            title: "These never show the desk through."
            titleColor: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            trail: Component {
                Button {
                    id: addButton
                    text: "Add app…"
                    filled: true
                    onClicked: page.offerApps(addButton)
                }
            }
        }
    }

    Component {
        id: throwDemo
        ThrowDemo { carry: page.throwCarrySeconds }
    }
}
