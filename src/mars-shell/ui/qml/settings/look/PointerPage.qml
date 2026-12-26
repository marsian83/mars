pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var pointer: pointerTopic.data
    readonly property var themes: pointer.themes ?? []
    readonly property var installed: themes.filter(theme => theme.source === "installed" || theme.source === "imported")
    readonly property var inEffect: pointer.in_effect ?? ({})
    readonly property var shown: lookPick.shown
    readonly property var shownTheme: themes.find(theme => theme.id === shown.theme) ?? null
    readonly property list<string> firstDot: customShown ? shownTheme.colours[0].dot : []
    readonly property bool customShown: shown.colour === "custom" && shownTheme !== null
    readonly property bool sizesKnown: pointer.sizes !== undefined
    readonly property var sizes: pointer.sizes ?? ({})
    readonly property int smallest: sizes.smallest ?? 0
    readonly property int largest: sizes.largest ?? 0
    readonly property int sizeInEffect: inEffect.size ?? smallest
    readonly property var shake: windowsTopic.data.shake ?? ({})
    readonly property bool shakeInstalled: !!shake.installed
    readonly property var press: windowsTopic.data.press ?? ({})
    readonly property bool pressInstalled: !!press.installed

    function attempt(change: var, settled: var): void {
        run("pointer.try", change, settled)
    }
    function sameLook(look: var, effect: var): bool {
        return look.theme === effect.theme && look.colour === effect.colour
               && (look.colour !== "custom" || (look.fill === effect.fill && look.outline === effect.outline))
    }
    function tryLook(look: var): void {
        lookPick.choose(look, (asked, done) => page.attempt(asked, done))
    }
    function tryColour(theme: string, colour: string): void {
        if (theme === shown.theme && colour === shown.colour)
            return
        if (colour !== "custom") {
            tryLook({ theme: theme, colour: colour })
            return
        }
        const dot = themes.find(entry => entry.id === theme).colours[0].dot
        const keeps = shown.colour === "custom"
        tryLook({ theme: theme, colour: "custom", fill: keeps ? shown.fill : dot[0], outline: keeps ? shown.outline : dot[1] })
    }
    function tryCustom(fill: string, outline: string): void {
        if (fill === shown.fill && outline === shown.outline)
            return
        tryLook({ theme: shown.theme, colour: "custom", fill: fill, outline: outline })
    }
    function hexOf(picked: color): string {
        return picked.toString().toUpperCase()
    }
    function openRepo(repo: string): void {
        launch("spawn.open", { uri: "https://github.com/" + repo }, null)
    }
    function tryArchive(path: string, done: var): void {
        run("pointer.import", { path: path }, (ok, reply) => {
            done(ok, reply)
            if (ok && page.visible)
                Qt.callLater(installedThemes.revealChoice)
        })
    }
    function install(path: string): void {
        if (fileChoice.running || lookPick.holding)
            return
        fileChoice.run(path, done => {
            if (path !== "") {
                page.tryArchive(path, done)
                return
            }
            page.runFor("pointer.import", "pointer.choose", {}, (ok, reply) => {
                if (ok && reply.path && page.visible)
                    page.tryArchive(reply.path, done)
                else
                    done(ok, reply)
            })
        })
    }

    HeldPick { id: lookPick; inEffect: page.inEffect; matches: (look, effect) => page.sameLook(look, effect) }
    preparingTrial: fileChoice.running || lookPick.holding
    InFlight { id: fileChoice }
    Pending { id: importing; active: fileChoice.running }
    Topic { id: pointerTopic; name: "pointer" }
    Topic { id: windowsTopic; name: "windows" }
    aside: [
        Menu { id: pageMenu },
        DropZone {
            anchors.fill: parent
            bare: true
            enabled: !fileChoice.running && !lookPick.holding
            onDropped: path => page.install(path)
        }
    ]
    unreached: pointerThemes.unreached
    onAskedAgain: pointerThemes.askAgain()

    Header {
        text: "Themes"
        first: true
        trail: Component {
            ProgressButton {
                label: "Install from file…"
                tip: "Choose or drop an Xcursor theme archive (ZIP or tar). Save keeps the theme."
                busy: importing.shown
                blocked: lookPick.holding ? "Wait for the pointer to finish changing" : ""
                onClicked: page.install("")
            }
        }
    }
    PointerThemes {
        id: pointerThemes
        enabled: !fileChoice.running
        themes: page.themes.filter(theme => !theme.source)
        shown: page.shown
        building: page.pointer.busy ?? ({})
        box: page.scroller
        onPicked: (theme, colour) => page.tryColour(theme, colour)
        onOpened: repo => page.openRepo(repo)
    }
    Header {
        text: "Installed themes"
        above: Tokens.groupGap
        visible: page.installed.length > 0
    }
    PointerInstalled {
        id: installedThemes
        visible: page.installed.length > 0
        enabled: !fileChoice.running
        themes: page.installed
        chosen: page.shown.theme ?? ""
        building: page.pointer.busy?.theme ?? ""
        box: page.scroller
        onPicked: (theme, colour) => page.tryColour(theme, colour)
    }

    Header {
        text: "Custom colours"
        above: Tokens.groupGap
        visible: page.customShown
        trail: Component {
            Button {
                kind: "link"
                text: "Reset"
                onClicked: page.tryCustom(page.firstDot[0], page.firstDot[1])
            }
        }
    }
    SettingsGroup {
        visible: page.customShown
        enabled: !fileChoice.running
        SettingsRow {
            title: "Fill"
            trail: Component {
                ColourPicker {
                    menu: pageMenu
                    colour: page.shown.fill ?? Theme.fg
                    tip: "Fill"
                    onPicked: picked => page.tryCustom(page.hexOf(picked), page.shown.outline)
                }
            }
        }
        SettingsRow {
            title: "Outline"
            trail: Component {
                ColourPicker {
                    menu: pageMenu
                    colour: page.shown.outline ?? Theme.bg
                    tip: "Outline"
                    onPicked: picked => page.tryCustom(page.shown.fill, page.hexOf(picked))
                }
            }
        }
    }

    Gap {}
    SettingsGroup {
        SliderRow {
            id: sizeRow
            visible: page.sizesKnown
            enabled: !fileChoice.running
            title: "Size"
            from: page.smallest
            to: page.largest
            step: 1
            position: page.sizeInEffect
            value: `${sizeRow.snappedValue} px`
            preview: size => Core.send("pointer.preview", { size: size })
            settle: (size, done) => page.attempt({ size: size }, done)
        }
        SettingsRow {
            title: "Shake pointer to find it"
            sub: page.shakeInstalled || !windowsTopic.ready ? "" : "The mars-shake plugin isn't loaded in Hyprland."
            titleTrail: Component {
                InfoMark {
                    heading: "Shake pointer to find it"
                    text: "Lost the pointer? Shake the mouse or swipe back and forth on the touchpad, and it grows for a moment."
                    demo: Component { ShortcutDemo { binding: ({ combos: [], demo: "shake" }); inputs: false } }
                }
            }
            enabled: page.shakeInstalled
            trail: Component {
                Switch {
                    checked: !!page.shake.on
                    act: (on, done) => page.run("windows.set", { shake: on }, done)
                }
            }
        }
        SettingsRow {
            title: "Press in where you click"
            sub: page.pressInstalled || !windowsTopic.ready ? "" : "The mars-press plugin isn't loaded in Hyprland."
            titleTrail: Component {
                InfoMark {
                    heading: "Press in where you click"
                    text: "A window gives a little under the pointer when you click or tap it, then springs back, so you see every click land."
                    demo: Component { ShortcutDemo { binding: ({ combos: [], demo: "press-in" }); inputs: false } }
                }
            }
            enabled: page.pressInstalled
            trail: Component {
                Switch {
                    checked: !!page.press.on
                    act: (on, done) => page.run("windows.set", { press: on }, done)
                }
            }
        }
    }
}
