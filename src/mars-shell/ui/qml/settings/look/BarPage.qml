pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var bar: barTopic.data
    readonly property string shape: bar.shape ?? ""
    readonly property bool solidBar: bar.solid === true
    readonly property string numbering: bar.numbering ?? ""
    readonly property bool fromZero: numbering !== "from_one"
    readonly property bool moved: bar.moved === true
    readonly property var shapeSubs: ({
        full: "Edge to edge along the top of the screen.",
        islands: "The bar's items sit on glass pills, with the wallpaper between them.",
        floating: "One rounded bar, set in from the screen's edges."
    })
    readonly property string modifier: Shell.inBrowser ? "Alt" : "Super"
    readonly property var numberingSubs: ({
        from_zero: `${modifier}+0 goes to the first workspace. The bar shows it as an icon.`,
        from_one: `${modifier}+1 goes to the first workspace, and ${modifier}+0 to the tenth.`
    })

    readonly property var windowGlass: windowsTopic.data.glass ?? ({})
    readonly property var glass: windowsTopic.data.panel_glass ?? ({})
    readonly property bool transparencyReduced: windowsTopic.data.transparency_reduced === true
    readonly property string glassChoice: glass.choice ?? "clear"
    readonly property var glassNames: ({ follow: "Follow windows", clear: "Clear", frosted: "Frosted", solid: "Solid", custom: "Custom" })
    readonly property string zeroIconName: (bar.zero_icons ?? []).find(icon => icon.key === bar.zero_icon)?.name ?? ""
    readonly property var panelLook: Object.assign({ blur: page.windowGlass.blur ?? 0 }, page.glass)

    readonly property var samplePresets: {
        const windowPresets = page.windowGlass.presets ?? ({})
        const own = page.glass.presets ?? ({})
        const shown = { follow: windowsTopic.data.own_glass ?? page.windowGlass }
        for (const key in own)
            shown[key] = Object.assign({ blur: windowPresets[key]?.blur ?? 0 }, own[key])
        return shown
    }

    function setGlass(change: var, then: var): void {
        run("windows.set", change, then)
    }

    Topic { id: barTopic; name: "bar" }
    Topic { id: windowsTopic; name: "windows" }
    Topic { id: wallpaperTopic; name: "wallpaper" }

    Header {
        text: "Items"
        first: true
        trail: Component {
            Button {
                kind: "link"
                text: "Reset"
                enabled: page.moved
                onClicked: page.runFor("bar.places", "bar.reset_places", {}, null)
            }
        }
    }
    Group {
        width: parent.width
        BarPlacesEditor {
            width: parent.width
            bar: page.bar
            byKeys: page.byKeys
            run: (verb, args, then) => page.runFor("bar.places", verb, args, then)
        }
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Shape"
            sub: page.shapeSubs[page.shape] ?? ""
            fitsTrail: true
            trail: Component {
                BarShapeChoices {
                    wallpaper: wallpaperTopic.data
                    look: page.panelLook
                    solid: page.solidBar
                    chosen: page.shape
                    act: (key, done) => page.runFor("bar.shape", "bar.set", { shape: key }, done)
                }
            }
        }
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Material"
            sub: page.transparencyReduced ? "Solid while Reduce transparency is on." : page.solidBar ? "Panels" : "Panels and bar"
            value: page.glassNames[page.glassChoice] ?? ""
            chevron: true
            clickable: true
            onClicked: page.enter("material")
        }
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Workspace numbers"
            sub: page.numberingSubs[page.numbering] ?? ""
            trail: Component {
                Segmented {
                    choices: [{ key: "from_zero", name: "Start at 0" }, { key: "from_one", name: "Start at 1" }]
                    chosen: page.numbering
                    act: (key, done) => page.runFor("bar.numbering", "bar.set", { numbering: key }, done)
                }
            }
        }
        SettingsRow {
            title: "Workspace 0 icon"
            sub: page.fromZero ? "" : "Used when numbers start at 0."
            value: page.zeroIconName
            enabled: page.fromZero
            chevron: true
            clickable: true
            onClicked: page.enter("zero_icon")
        }
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            title: "Shortcuts in Notifications"
            sub: "Night light, screenshot, recording, clipboard and Settings, under your notifications."
            trail: Component {
                Switch {
                    checked: page.bar.shortcuts ?? true
                    act: (on, done) => page.runFor("bar.shortcuts", "bar.set", { shortcuts: on }, done)
                }
            }
        }
    }

    subpages: [
        BarMaterialPage {
            wallpaper: wallpaperTopic.data
            presets: page.samplePresets
            chosen: page.glassChoice
            shape: page.shape
            solidBar: page.solidBar
            transparencyReduced: page.transparencyReduced
            setGlass: page.setGlass
            runFor: page.runFor
        },
        BarCustomPage {
            glass: page.glass
            bendInstalled: !!page.windowGlass.bend_installed
            setGlass: page.setGlass
        },
        BarZeroIconPage {
            icons: page.bar.zero_icons ?? []
            chosen: page.bar.zero_icon ?? null
            runFor: page.runFor
        }
    ]
}
