pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var pointer: pointerTopic.data
    readonly property var themes: pointer.themes ?? []
    readonly property var inEffect: pointer.in_effect ?? ({})
    readonly property var shown: lookPick.shown
    readonly property var shownTheme: themes.find(theme => theme.id === shown.theme) ?? null
    readonly property list<string> firstDot: shownTheme ? shownTheme.colours[0].dot : []
    readonly property bool customShown: shown.colour === "custom" && shownTheme !== null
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

    HeldPick { id: lookPick; inEffect: page.inEffect; matches: (look, effect) => page.sameLook(look, effect) }
    Topic { id: pointerTopic; name: "pointer" }
    Topic { id: windowsTopic; name: "windows" }
    aside: Menu { id: pageMenu }
    unreached: pointerThemes.unreached
    onAskedAgain: pointerThemes.askAgain()

    Header { text: "Themes"; first: true }
    PointerThemes {
        id: pointerThemes
        themes: page.themes
        shown: page.shown
        building: page.pointer.busy ?? ({})
        box: page.scroller
        onPicked: (theme, colour) => page.tryColour(theme, colour)
        onOpened: repo => page.openRepo(repo)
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
        PointerSizeRow {
            title: "Size"
            page: page
            pointer: page.pointer
        }
        ShakeRow {
            page: page
            windows: windowsTopic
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
