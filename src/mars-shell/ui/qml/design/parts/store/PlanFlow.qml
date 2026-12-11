pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: flow

    property bool seeing: false
    property bool follows: true
    property int asked: 0
    property var plan: null
    property list<string> jobTitles
    property string changedWords
    property string handledJob
    property bool dismissing: false

    readonly property var job: jobTopic.data
    readonly property bool followed: jobTopic.ready
    readonly property bool jobEnded: ["done", "failed", "canceled"].includes(job.stage ?? "")
    readonly property bool endSaysNothing: job.stage === "canceled" || job.error?.code === "canceled"
                                           || (job.stage === "done" && job.outcome?.restart !== true
                                               && (job.outcome?.hook_errors ?? []).length === 0
                                               && (job.outcome?.pacnew ?? 0) === 0)
    readonly property bool ownsEveryJob: jobTitles.length === 0
    readonly property bool dismissNow: jobEnded && endSaysNothing && seeing && ownsEveryJob
    readonly property bool jobIsOurs: jobTitles.includes(job.title ?? "") && (job.apps ?? []).length === 0
    readonly property bool ourJobRuns: jobIsOurs && !jobEnded
    readonly property bool ourJobAwaitsEnd: jobIsOurs && jobEnded && job.id !== handledJob

    onDismissNowChanged: if (dismissNow) dismissEndedJob()
    onOurJobAwaitsEndChanged: if (ourJobAwaitsEnd) endOurJob()

    signal dropped()
    signal ourJobEnded(ended: var, problem: string, notice: string)

    function ask(kind: string, id: string): void {
        StorePlanning.id = ["install", "install_anyway"].includes(kind) ? id : ""
        if (kind === "update_all" || kind === "repair")
            planSheet.wait(kind)
        askWith("store.plan", id === "" ? { kind: kind } : { kind: kind, id: id }, kind, "")
    }
    function askWith(verb: string, args: var, kind: string, note: string): void {
        if (jobEnded)
            handledJob = job.id
        dismissEndedJob()
        const mine = ++asked
        plan = null
        planSheet.note = note
        Core.call(verb, args, (ok, reply) => {
            if (mine !== flow.asked)
                return
            if (!ok) {
                StorePlanning.id = ""
                planSheet.fail(kind, Format.failure(reply))
                return
            }
            flow.plan = flow.planFrom(reply.plan)
            flow.planned()
        })
    }
    function planFrom(given: var): var {
        const first = given.system_first ?? null
        return {
            id: given.id, kind: given.kind, title: given.title ?? "",
            packages: given.packages ?? [], download: given.download ?? 0,
            installedDelta: given.installed_delta ?? 0, free: given.free ?? 0,
            enoughSpace: given.enough_space !== false, restart: given.restart === true,
            systemFirst: first === null ? null : { count: first.count, download: first.download, restart: first.restart === true },
            firstAur: given.first_aur ?? [], news: given.news ?? [], newsChecked: given.news_checked !== false,
            endsHolds: given.ends_holds === true, held: given.held ?? null
        }
    }
    function needsPlanSheet(): bool {
        return plan.kind === "update_all" || plan.kind === "repair" || plan.systemFirst !== null
            || plan.news.length > 0 || !plan.enoughSpace
    }
    function planned(): void {
        if (plan.endsHolds)
            askPastHolds()
        else
            showPlanned()
    }
    function askPastHolds(): void {
        const mine = asked
        const version = plan.held?.version ?? ""
        holdsDialog.askWithAnswer(`Install ${[plan.title, version].filter(part => part !== "").join(" ")} anyway?`,
                                  pastHoldsWords(plan.title, plan.held?.also ?? []), "Install Anyway", confirmed => {
            if (mine !== flow.asked)
                return
            if (confirmed) {
                flow.showPlanned()
                return
            }
            StorePlanning.id = ""
            flow.asked++
            flow.dropped()
        })
    }
    function pastHoldsWords(title: string, also: var): string {
        const words = `Your computer didn't start the last time it had this version. If ${title} wasn't the cause, it's safe to install. If it fails again, your computer goes back by itself.`
        if (also.length === 0)
            return words
        const named = Format.names(also.map(skipped => `${skipped.name} ${skipped.version ?? ""}`.trim()), also.length)
        const together = also.length === 1 ? "skipped too" : also.length === 2 ? "both skipped too" : "all skipped too"
        return `${words} It also installs ${named}, ${together}.`
    }
    function showPlanned(): void {
        if (needsPlanSheet()) {
            StorePlanning.id = ""
            planSheet.show(plan)
        }
        else
            afterPlanSheet()
    }
    function afterPlanSheet(): void {
        if (plan.firstAur.length === 0) {
            run()
            return
        }
        StorePlanning.id = ""
        planSheet.close()
        aurSheet.show(plan)
    }
    function run(): void {
        const mine = asked
        planSheet.running = true
        aurSheet.running = true
        Core.call("store.run", { plan: plan.id }, (ok, reply) => {
            if (mine === flow.asked)
                flow.ran(ok, Format.failure(reply))
        })
    }
    function ran(ok: bool, problem: string): void {
        planSheet.running = false
        aurSheet.running = false
        StorePlanning.id = ""
        if (ok) {
            planSheet.close()
            aurSheet.close()
            return
        }
        if (aurSheet.isOpen) {
            aurSheet.problem = problem
            return
        }
        if (!planSheet.isOpen)
            planSheet.show(plan)
        planSheet.problem = problem
    }
    function dismissEndedJob(): void {
        if (!jobEnded || !(ownsEveryJob || jobIsOurs))
            return
        const logged = Core.logged("store: dismiss a finished job")
        dismissing = true
        Core.call("store.dismiss", { job: job.id }, (ok, reply) => {
            flow.dismissing = false
            logged(ok, reply)
        })
    }
    function endOurJob(): void {
        const ended = job
        dismissEndedJob()
        handledJob = ended.id
        ourJobEnded(ended, problemOf(ended), noticeOf(ended))
    }
    function problemOf(ended: var): string {
        if (ended.stage === "failed" && ended.error?.code !== "canceled")
            return ended.error?.msg ?? ""
        const hookErrors = ended.outcome?.hook_errors ?? []
        if (ended.stage !== "done" || hookErrors.length === 0)
            return ""
        return `${changedWords}, but a step after it failed (${hookErrors.join(", ")}).`
    }
    function noticeOf(ended: var): string {
        if (ended.stage !== "done")
            return ""
        const pacnew = ended.outcome?.pacnew ?? 0
        const kept = pacnew > 0 ? `${Format.count(pacnew, "new settings file", "new settings files")} saved as .pacnew.` : ""
        const restart = ended.outcome?.restart === true ? "Restart to finish." : ""
        return [restart, kept].filter(words => words !== "").join(" ")
    }

    Topic { id: jobTopic; name: flow.follows || flow.dismissing ? "store.job" : "" }

    ConfirmDialog { id: holdsDialog }
    PlanSheet {
        id: planSheet
        onContinued: flow.afterPlanSheet()
        onDismissed: {
            flow.asked++
            flow.dropped()
        }
    }
    AurSheet {
        id: aurSheet
        onContinued: flow.run()
        onDismissed: {
            flow.asked++
            flow.dropped()
        }
    }
}
