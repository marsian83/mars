pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: changes

    required property SettingsPage page
    required property PlayFacts facts
    required property bool seen

    property var asked: null
    property var waiting: null
    property var failed: null
    property var restarting: null
    property bool cancelsEarly: false
    readonly property bool installs: waiting !== null
    readonly property bool installTurns: installs && flow.turns
    readonly property bool steamRestarts: restarting !== null || (facts.listed.changing ?? null) !== null
    readonly property var job: flow.job
    readonly property bool installCancels: flow.ourJobRuns && job.cancellable === true
    readonly property real installShare: flow.ourJobRuns ? job.fraction ?? -1 : -1
    readonly property string installWords: flow.ourJobRuns ? Format.storeStage(job) : "Getting ready"

    function installsFor(game: var, key: string): bool {
        return isFor(waiting, game, key)
    }
    function failedFor(game: var, key: string): bool {
        return isFor(failed, game, key)
    }
    function restartsFor(game: var, key: string): bool {
        if (restarting !== null)
            return isFor(restarting, game, key)
        return key === "run_with" ? facts.toolChanges(game) : key === "set_up" && facts.listed.changing?.set_up === true
    }
    function isFor(change: var, game: var, key: string): bool {
        return change !== null && change.key === key && change.game?.id === game?.id
    }
    function choose(game: var, key: string, value: var, done: var): void {
        const change = { game: game, key: key, value: value, tool: null, changesTool: false, setsUp: false, app: "", done: done }
        if (value === facts.usual[key]) {
            if (installsFor(game, key))
                cancelInstall()
            failed = null
            send(change)
            return
        }
        change.app = appFor(game, key)
        change.setsUp = facts.needsSetUp(game)
        if (key === "upscale" && !facts.upscales(game)) {
            change.changesTool = true
            change.tool = facts.geProton
        }
        start(change)
    }
    function runWith(game: var, tool: var, done: var): void {
        const app = tool === facts.geProton && !facts.upscalerInstalled ? facts.upscalerApp : ""
        start({ game: game, key: "run_with", value: null, tool: tool, changesTool: true, setsUp: false, app: app, done: done })
    }
    function appFor(game: var, key: string): string {
        if (key === "upscale")
            return facts.upscales(game) || facts.upscalerInstalled ? "" : facts.upscalerApp
        return ["frame_limit", "overlay"].includes(key) && !facts.overlayInstalled ? facts.overlayApp : ""
    }
    function start(change: var): void {
        failed = null
        const restarts = change.changesTool || change.setsUp
        if (change.app === "" && !restarts)
            send(change)
        else if (change.app !== "" && installsFor(change.game, change.key))
            waiting = change
        else if (installs)
            refuse(change, `${facts.appName(waiting.app)} is still being installed`, "Choose this again when it’s ready.")
        else if (restarts && facts.playing !== null)
            refuse(change, `Close ${facts.playing.name} first`, "Steam has to restart for this, and that would end your game.")
        else if (restarts && steamRestarts)
            refuse(change, "Steam is restarting", "Choose this again in a moment.")
        else if (restarts && !facts.steamReady)
            askToOpenSteam(change)
        else
            ask(change)
    }
    function askToOpenSteam(change: var): void {
        change.done(false, null)
        asking.ask("Open Steam once first", "Sign in to Steam, then choose this again.", "Open Steam",
                   () => page.launch("spawn.app", { desktop_id: "steam" }, null))
    }
    function refuse(change: var, heading: string, words: string): void {
        change.done(false, null)
        refusing.tell(heading, words)
    }
    function ask(change: var): void {
        asked = change
        if (change.app !== "")
            tellSize(change)
        asking.askWithAnswer(questions.heading(change), questions.words(change, 0), questions.button(change), agreed => {
            asked = null
            if (!agreed)
                change.done(false, null)
            else if (change.app !== "")
                install(change)
            else
                send(change)
        })
    }
    function tellSize(change: var): void {
        Core.call("store.plan", { kind: "install", id: change.app }, (ok, reply) => {
            if (ok && changes.asked === change)
                asking.text = questions.words(change, reply.plan.installed_delta ?? 0)
        })
    }
    function send(change: var): void {
        const whose = change.game === null ? {} : { game: change.game.id }
        const setting = change.key === "run_with" ? null : Object.assign({ [change.key]: change.value }, whose)
        if (!change.changesTool && !change.setsUp) {
            page.run("gamemode.set", setting, change.done)
            return
        }
        const asked = { set_up: change.setsUp }
        if (change.changesTool)
            asked.run_with = Object.assign(change.tool === null ? {} : { tool: change.tool }, whose)
        if (setting !== null)
            asked.then = setting
        changeSteam(change, asked)
    }
    function changeSteam(change: var, asked: var): void {
        restarting = change
        page.run("gamemode.change_steam", asked, (ok, reply) => {
            if (changes.restarting === change)
                changes.restarting = null
            change.done(ok, reply)
        })
    }
    function setUp(): void {
        if (!steamRestarts)
            changeSteam({ game: null, key: "set_up", done: () => {} }, { set_up: true })
    }
    function reset(game: var): void {
        page.run("gamemode.reset", { game: game.id }, null)
    }
    function backToGame(): void {
        page.run("gamemode.back_to_game", {}, null)
    }
    function restartGame(): void {
        const open = facts.playing
        asking.ask(`Restart ${open.name}?`, "Save your game first. Anything not saved is lost.", "Restart Game",
                   () => page.run("gamemode.restart_game", { pid: open.pid }, null))
    }
    function getSteam(): void {
        if (installs)
            return
        failed = null
        install({ game: null, key: "steam", app: facts.steamApp, done: () => {} })
    }
    function install(change: var): void {
        waiting = change
        cancelsEarly = false
        flow.ask("install", change.app)
    }
    function installEnded(ended: var): void {
        const change = waiting
        waiting = null
        if (change === null)
            return
        if (ended?.stage === "done") {
            if (change.app !== facts.steamApp)
                send(Object.assign(change, { installed: true }))
            return
        }
        if (ended?.stage === "failed" && ended.error?.code !== "canceled")
            failed = { game: change.game, key: change.key, error: ended.error }
        change.done(false, null)
    }
    function cancelInstall(): void {
        const change = waiting
        waiting = null
        change.done(false, null)
        cancelsEarly = !flow.ourJobRuns
        if (cancelsEarly)
            flow.drop()
        else
            cancelJob()
    }
    function cancelJob(): void {
        cancelsEarly = false
        Core.call("store.cancel", { job: job.id }, Core.logged("gamemode: cancel an install"))
    }

    PlayQuestions {
        id: questions
        facts: changes.facts
    }
    ConfirmDialog { id: asking }
    ConfirmDialog {
        id: refusing
        cancelText: "Not Now"
    }
    PlanFlow {
        id: flow
        agreed: changes.waiting?.key !== "steam"
        follows: changes.seen || changes.installs
        ownsEveryJob: false
        onOurJobRunsChanged: if (ourJobRuns && changes.cancelsEarly) changes.cancelJob()
        onOurJobEnded: ended => changes.installEnded(ended)
        onDropped: changes.installEnded(null)
    }
}
