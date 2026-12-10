pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var choices: gameTopic.data.choices ?? ({})
    readonly property bool upscalerInstalled: !!gameTopic.data.upscaler_installed
    readonly property bool overlayInstalled: !!gameTopic.data.overlay_installed
    readonly property bool upscaleOn: !!choices.upscale
    readonly property var steam: gameTopic.data.steam ?? null
    readonly property bool everyGameWrapped: !!steam && steam.games > 0 && steam.with_mars_game === steam.games
    readonly property bool everyGameUsesIt: everyGameWrapped && steam.ge_by_default !== false
    readonly property var fsrRatios: ({ "0.5": 2, "0.67": 1.5, "0.77": 1.3 })
    readonly property bool seen: OnScreen.shown
    readonly property string geProtonId: "pkg:proton-ge-custom-bin"
    readonly property bool geProtonOffered: !!gameTopic.data.steam_installed && !upscalerInstalled
    readonly property bool geProtonJob: (flow.job.apps ?? []).includes(geProtonId)
    readonly property bool geProtonJobRuns: geProtonJob && !flow.jobEnded
    readonly property string geProtonFailure: geProtonJob && flow.job.stage === "failed" && flow.job.error?.code !== "canceled"
                                              ? flow.job.error?.msg ?? "" : ""
    property bool gettingGeProton: false

    onGeProtonJobRunsChanged: if (!geProtonJobRuns) gettingGeProton = false

    function set(change: var, then: var): void {
        run("gamemode.set", change, then)
    }

    function setEveryGame(on: bool, settled: var): void {
        run("gamemode.launch_options", { on: on }, settled)
    }
    function everyGameWords(on: bool): string {
        const proton = page.upscalerInstalled
        return (on ? "Every installed game gets mars-game %command% in its launch options, so Upscale and the overlay reach it" + (proton ? ", and Windows games run on GE-Proton unless a game's Properties pick another Proton" : "") + ". Options a game already has are kept."
                   : "mars-game %command% comes out of every game's launch options" + (proton ? ", and Steam's own Proton is the default again" : "") + ". The rest of each game's options are kept.")
               + " Steam closes while this happens and opens again afterwards."
    }
    function getGeProton(): void {
        gettingGeProton = true
        flow.ask("install", geProtonId)
    }
    function geProtonWords(): string {
        if (geProtonJobRuns)
            return Format.storeStage(flow.job)
        if (geProtonFailure !== "")
            return geProtonFailure
        return "Runs many Windows games better. It also lets Upscale work."
    }
    function upscaledSize(): string {
        const ratio = fsrRatios[String(choices.render_scale ?? 0.67)] ?? 1.5
        const pixels = Shell.devicePixelRatio(page)
        return `${Math.round(Screen.width * pixels / ratio)}×${Math.round(Screen.height * pixels / ratio)}`
    }

    function steamCount(): string {
        if (!steam || steam.games === 0)
            return "No games installed"
        if (everyGameWrapped && steam.ge_by_default === false)
            return "GE-Proton isn't Steam's default yet"
        if (everyGameWrapped)
            return `All ${steam.games} games use it`
        if (steam.with_mars_game === 0)
            return "Steam closes and reopens to change this"
        return `${steam.with_mars_game} of ${steam.games} games use it`
    }

    Topic { id: gameTopic; name: "gamemode" }
    Component.onCompleted: run("gamemode.recount", {}, null)

    component ChoiceSwitch: SwitchRow {
        values: page.choices
        act: (change, done) => page.set(change, done)
    }

    PageNote {
        text: "While a game started from Steam is the window in focus."
    }
    Gap {}
    SettingsGroup {
        ChoiceSwitch {
            key: "hold_notifications"
            title: "Hold notifications"
            sub: "They wait in the notification centre. Critical ones still show."
        }
        ChoiceSwitch {
            key: "mute_clicks"
            title: "Mute key and click sounds"
        }
        ChoiceSwitch {
            key: "keep_awake"
            title: "Keep the screen awake"
            sub: "No dimming, lock or sleep, also when you play with a controller."
        }
        ChoiceSwitch {
            key: "performance_on_battery"
            title: "Performance mode on battery"
            sub: "On the charger it is already on."
        }
    }
    Header { text: "Picture" }
    PageNote {
        text: "Upscaling and the overlay need mars-game %command% in a game's Steam launch options."
    }
    Gap {}
    SettingsGroup {
        SettingsRow {
            visible: page.geProtonOffered
            title: "GE-Proton"
            sub: page.geProtonWords()
            trail: Component {
                ProgressButton {
                    label: "Get"
                    busy: page.geProtonJobRuns || geProtonPlanning.shown
                    progress: page.geProtonJobRuns && flow.job.fraction !== null && flow.job.fraction !== undefined ? flow.job.fraction : -1
                    cancellable: page.geProtonJobRuns && flow.job.cancellable === true
                    onClicked: page.getGeProton()
                    onCancelled: Core.call("store.cancel", { job: flow.job.id }, Core.logged("gamemode: cancel GE-Proton"))
                }
            }
        }
        SettingsRow {
            visible: page.steam !== null
            title: "Use for every game"
            sub: page.steamCount()
            busy: !!page.steam && page.steam.busy
            enabled: !!page.steam && page.steam.games > 0 && !page.steam.busy
            trail: Component {
                Switch {
                    checked: page.everyGameUsesIt
                    asks: (on, answered) => confirmDialog.askWithAnswer(on ? "Use mars-game for every game?" : "Stop using mars-game?",
                                                                        page.everyGameWords(on), "Close Steam and continue", answered)
                    act: (on, done) => page.setEveryGame(on, done)
                }
            }
        }
        ChoiceSwitch {
            key: "upscale"
            title: "Upscale"
            sub: page.upscalerInstalled ? "Windows games on GE-Proton draw fewer pixels and are scaled up to the screen: more frames, a softer picture." : "GE-Proton isn't installed"
            enabled: page.upscalerInstalled
        }
        SettingsRow {
            nested: true
            title: "Render scale"
            sub: `In the game, choose Fullscreen and ${page.upscaledSize()}`
            visible: page.upscaleOn && page.upscalerInstalled
            trail: Component {
                PillRow {
                    choices: [{ key: 0.5, name: "Performance" }, { key: 0.67, name: "Balanced" }, { key: 0.77, name: "Quality" }]
                    chosen: page.choices.render_scale ?? null
                    act: (key, done) => page.set({ render_scale: key }, done)
                }
            }
        }
        ChoiceSwitch {
            key: "overlay"
            title: "Performance overlay"
            sub: page.overlayInstalled ? "Frame rate, frame times, load and watts. Right Shift + F12 hides it." : "MangoHud isn't installed"
            enabled: page.overlayInstalled
        }
    }
    Pending { id: geProtonPlanning; active: StorePlanning.id === page.geProtonId }
    aside: [
        ConfirmDialog { id: confirmDialog },
        PlanFlow {
            id: flow
            follows: page.seen || page.gettingGeProton
            seeing: page.seen
            onDropped: page.gettingGeProton = false
        }
    ]
}
