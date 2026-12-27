pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: jobs

    required property Menu menu
    required property list<string> installed
    required property list<string> names
    required property list<string> offered
    property bool shown: false
    property bool needed: false
    property string asked
    property string askedName
    property string verb
    property bool ended: false
    property string jobNotice
    signal started()
    signal failed(string problem)

    readonly property int arrivalWaitMs: 15000
    readonly property var job: flow.job
    readonly property bool jobRuns: flow.ourJobRuns
    readonly property bool cancellable: jobRuns && job.cancellable === true
    readonly property bool busy: asked !== "" || jobRuns
    readonly property bool turns: flow.turns || ended

    onInstalledChanged: if (ended && listShowsIt()) finish()

    function listShowsIt(): bool {
        const isInstalled = installed.includes(asked)
        return verb === "install" ? isInstalled : !isInstalled
    }
    function appOf(pkg: string): string {
        return `pkg:${pkg}`
    }
    function isFor(which: var, pkg: string, name: string): bool {
        return which.title === name || (which.apps ?? []).includes(appOf(pkg))
    }
    function works(pkg: string, name: string): bool {
        return jobRuns ? isFor(job, pkg, name) : asked === pkg
    }
    function turnsFor(pkg: string, name: string): bool {
        return turns && works(pkg, name)
    }
    function blockedWords(pkg: string, name: string): string {
        return turns && !works(pkg, name) ? "Another extension is being changed" : ""
    }
    function progressOf(pkg: string, name: string): real {
        return works(pkg, name) && jobRuns ? job.fraction ?? -1 : -1
    }
    function stageOf(pkg: string, name: string): string {
        return works(pkg, name) && jobRuns ? Format.storeStage(job) : ""
    }
    function askRemove(button: Item, pkg: string, name: string, size: string): void {
        const freed = size !== "" ? ` This frees ${size}.` : ""
        if (busy)
            return
        menu.confirm(button, "Remove", `Remove ${name}?${freed}`, () => {
            jobs.begin("remove", pkg, name)
            flow.askWith("store.plan", { kind: "packages", title: name, remove: [pkg] }, "remove", "")
        })
    }
    function get(pkg: string, name: string): void {
        if (busy)
            return
        begin("install", pkg, name)
        flow.ask("install", appOf(pkg))
    }
    function cancel(): void {
        Core.call("store.cancel", { job: job.id }, Core.logged("extensions: cancel a job"))
    }
    function begin(what: string, pkg: string, name: string): void {
        started()
        jobNotice = ""
        verb = what
        ended = false
        asked = pkg
        askedName = name
    }
    function finish(): void {
        asked = ""
        askedName = ""
        ended = false
    }
    function jobEnded(outcome: var, problem: string, notice: string): void {
        if (problem !== "")
            failed(problem)
        jobNotice = notice
        if (asked !== "" && !isFor(outcome, asked, askedName))
            return
        ended = true
        if (outcome.stage !== "done" || asked === "" || listShowsIt())
            finish()
    }

    Timer {
        interval: jobs.arrivalWaitMs
        running: jobs.ended && jobs.asked !== ""
        onTriggered: jobs.finish()
    }
    PlanFlow {
        id: flow
        agreed: jobs.verb === "remove"
        follows: jobs.needed || jobs.asked !== ""
        seeing: jobs.shown
        ownsEveryJob: false
        jobTitles: jobs.names
        jobApps: jobs.offered
        changedWords: jobs.verb === "install" ? "The extension was installed" : "The extension was removed"
        onDropped: jobs.finish()
        onOurJobEnded: (outcome, problem, notice) => jobs.jobEnded(outcome, problem, notice)
    }
}
