pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: removal

    required property Menu menu
    required property AppsFacts facts
    required property var app
    required property bool shown
    property var asked: null
    property Item button: null
    property list<string> agreed: []
    property bool sent: false
    property bool ended: false
    property string notice
    signal started()
    signal failed(string problem)

    readonly property int goneWaitMs: 15000
    readonly property bool jobRuns: flow.ourJobRuns
    readonly property bool cancellable: jobRuns && flow.job.cancellable === true
    readonly property bool gone: asked !== null && facts.appWith(asked.id) === null
    readonly property string shownId: app.id
    readonly property bool here: asked === null || asked.id === app.id
    readonly property bool turns: flow.turns || ended
    readonly property bool working: here && turns
    readonly property string blocked: !here && turns ? "Another app is being removed" : ""
    readonly property real progress: working && jobRuns ? flow.job.fraction ?? -1 : -1

    onShownChanged: if (!shown) letGoOfQuestion()
    onShownIdChanged: letGoOfQuestion()
    onGoneChanged: if (gone && ended) Qt.callLater(removal.finish)

    function ask(from: Item): void {
        if (asked !== null)
            return
        started()
        notice = ""
        button = from
        agreed = []
        asked = app
        plan()
    }
    function plan(): void {
        flow.askWith("store.plan", { kind: "packages", title: asked.name, remove: [asked.package] }, "remove", "")
    }
    function confirm(planned: var, asking: int): void {
        const names = planned.packages.map(row => row.name).sort()
        if (names.join(" ") === agreed.join(" ")) {
            flow.goOn(asking)
            return
        }
        sent = false
        if (!shown || !here || button === null) {
            flow.drop()
            finish()
            return
        }
        flow.waitForAnswer()
        menu.confirmWithAnswer(button, "Remove", questionFor(planned, names), confirmed => {
            if (!confirmed) {
                flow.drop()
                removal.finish()
                return
            }
            removal.agreed = names
            removal.sent = true
            removal.plan()
        })
    }
    function questionFor(planned: var, names: list<string>): string {
        const others = facts.listed.filter(app => app.id !== asked.id && names.includes(app.package)).map(app => app.name)
        const together = others.length === 0 ? "" : `${Format.listed(others)} ${others.length === 1 ? "goes" : "go"} too.`
        const hasParts = names.some(name => name !== asked.package && !facts.listed.some(app => app.package === name))
        const parts = hasParts ? `, including parts only ${others.length === 0 ? "it uses" : "they use"}` : ""
        const freed = planned.installedDelta < 0 ? `This frees ${Format.bytes(-planned.installedDelta)}${parts}.` : ""
        const stays = `Your files and ${others.length === 0 ? "its" : "their"} settings stay.`
        return [`Remove ${asked.name}?`, together, freed, stays].filter(words => words !== "").join(" ")
    }
    function letGoOfQuestion(): void {
        if (asked === null || sent)
            return
        menu.dismiss()
        flow.drop()
        finish()
    }
    function finish(): void {
        asked = null
        agreed = []
        sent = false
        ended = false
    }
    function cancel(): void {
        Core.call("store.cancel", { job: flow.job.id }, Core.logged("apps: cancel a removal"))
    }
    function jobEnded(outcome: var, problem: string, said: string): void {
        if (problem !== "")
            failed(problem)
        notice = said
        ended = true
        if (outcome.stage !== "done" || asked === null || gone)
            finish()
    }

    Timer {
        interval: removal.goneWaitMs
        running: removal.ended && removal.asked !== null
        onTriggered: removal.finish()
    }
    PlanFlow {
        id: flow
        agreed: removal.sent
        follows: (removal.shown && removal.app.removable) || removal.asked !== null
        seeing: removal.shown
        ownsEveryJob: false
        jobTitles: [(removal.asked ?? removal.app).name]
        jobApps: [`pkg:${(removal.asked ?? removal.app).package}`]
        jobKind: "remove"
        changedWords: "The app was removed"
        confirms: (planned, asking) => removal.confirm(planned, asking)
        onDropped: removal.finish()
        onOurJobEnded: (outcome, problem, said) => removal.jobEnded(outcome, problem, said)
    }
}
