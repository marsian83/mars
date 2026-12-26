pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: flow

    readonly property string restartWords: "Restart to finish."
    property bool seeing: false
    property bool follows: true
    property bool vaur: false
    property int asked: 0
    property var plan: null
    property list<string> jobTitles
    property list<string> jobApps
    property bool ownsEveryJob: jobTitles.length === 0
    property string changedWords
    property string handledJob
    property string startedJob
    property bool dismissing: false
    property bool continuing: false

    readonly property var job: jobTopic.data
    readonly property bool followed: jobTopic.ready
    readonly property bool jobEnded: ["done", "failed", "canceled"].includes(job.stage ?? "")
    readonly property bool stoppedPartway: job.kind === "update_all" && job.stage === "canceled" && job.outcome?.unchanged === false
    readonly property bool endSaysNothing: (!stoppedPartway && (job.stage === "canceled" || job.error?.code === "canceled"))
                                           || (job.stage === "done" && job.outcome?.restart !== true
                                               && (job.outcome?.hook_errors ?? []).length === 0
                                               && (job.outcome?.pacnew ?? 0) === 0
                                               && (job.outcome?.joined ?? []).length === 0
                                               && (job.outcome?.not_started ?? []).length === 0
                                               && (job.outcome?.not_built ?? []).length === 0)
    readonly property bool dismissNow: jobEnded && endSaysNothing && seeing && ownsEveryJob
    readonly property bool jobIsStarted: startedJob !== "" && job.id === startedJob
    readonly property bool jobIsOurs: !ownsEveryJob && (jobIsStarted || jobIsNamed())
    readonly property bool ourJobRuns: jobIsOurs && !jobEnded
    readonly property bool ourJobAwaitsEnd: jobIsOurs && jobEnded && job.id !== handledJob

    onDismissNowChanged: if (dismissNow) dismissEndedJob()
    onOurJobAwaitsEndChanged: if (ourJobAwaitsEnd) endOurJob()

    signal dropped()
    signal ourJobEnded(ended: var, problem: string, notice: string)

    function jobIsNamed(): bool {
        const apps = job.apps ?? []
        return apps.length === 0 ? jobTitles.includes(job.title ?? "") : apps.some(app => jobApps.includes(app))
    }
    function ask(kind: string, id: string): void {
        const installing = ["install", "install_anyway"].includes(kind)
        StorePlanning.id = installing ? id : ""
        if (kind === "update_all" || kind === "repair")
            planSheet.wait(kind)
        const args = id === "" ? { kind: kind } : { kind: kind, id: id }
        if (installing && vaur)
            args.vaur = true
        askWith("store.plan", args, kind, "")
    }
    function askWith(verb: string, args: var, kind: string, note: string): void {
        if (jobEnded)
            handledJob = job.id
        dismissEndedJob()
        startedJob = ""
        const mine = ++asked
        plan = null
        continuing = false
        revision.drop()
        planSheet.note = note
        Core.call(verb, args, (ok, reply) => {
            if (mine !== flow.asked)
                return
            if (!ok) {
                StorePlanning.id = ""
                planSheet.fail(kind, Format.failure(reply))
                return
            }
            const nextPlan = flow.planFrom(reply.plan)
            if (args.vaur === true && reply.plan.aur?.length > 0 && !nextPlan.vaurMatched) {
                StorePlanning.id = ""
                planSheet.fail(kind, "The Store did not confirm the VAUR check. Restart the Store and try again.")
                return
            }
            flow.plan = nextPlan
            flow.planned()
        })
    }
    function planFrom(given: var): var {
        const first = given.system_first ?? null
        const aur = given.aur ?? []
        return {
            id: given.id, kind: given.kind, title: given.title ?? "",
            packages: given.packages ?? [], download: given.download ?? 0,
            installedDelta: given.installed_delta ?? 0, free: given.free ?? 0,
            enoughSpace: given.enough_space !== false, restart: given.restart === true,
            systemFirst: first === null ? null : { count: first.count, download: first.download, restart: first.restart === true },
            firstAur: given.first_aur ?? [], news: given.news ?? [], newsChecked: given.news_checked !== false,
            aurUpdates: given.aur_updates ?? [], aurUnread: given.aur_unread ?? [],
            aurChecked: given.aur_checked !== false, aurChecking: given.aur_checking === true,
            aurChosen: given.aur_chosen ?? [],
            vaurMatched: aur.length > 0 && aur.every(piece => piece.vaur_match === true),
            endsHolds: given.ends_holds === true, held: given.held ?? null, replaces: given.replaces ?? [],
            removes: given.removes ?? [], aurWaits: given.aur_waits === true,
            services: { start: given.services?.start ?? [], join: given.services?.join ?? [] }
        }
    }
    function needsPlanSheet(): bool {
        return plan.kind === "update_all" || plan.kind === "repair" || plan.systemFirst !== null
            || plan.news.length > 0 || !plan.enoughSpace || plan.replaces.length > 0
            || plan.services.start.length > 0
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
            flow.drop()
            flow.dropped()
        })
    }
    function drop(): void {
        StorePlanning.id = ""
        continuing = false
        asked++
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
            settleAur()
        }
        else
            afterPlanSheet()
    }
    function settleAur(): void {
        if (plan.aurChecking)
            revision.check(plan.id)
        else if (aurChoicePlanned())
            revision.drop()
        else
            revision.choose(plan.id, planSheet.chosenAur)
    }
    function aurChoicePlanned(): bool {
        const wanted = planSheet.chosenAur
        return wanted.length === plan.aurChosen.length && wanted.every(base => plan.aurChosen.includes(base))
    }
    function planAccepted(): void {
        if (plan.aurChecking || aurChoicePlanned()) {
            revision.drop()
            afterPlanSheet()
            return
        }
        continuing = true
        planSheet.running = true
        planSheet.problem = ""
        if (!revision.choosing)
            revision.choose(plan.id, planSheet.chosenAur)
        revision.hurry()
    }
    function takeChosen(given: var): void {
        plan = planFrom(given)
        planSheet.revise(plan)
        if (!continuing)
            return
        continuing = false
        planSheet.running = false
        if (plan.enoughSpace)
            afterPlanSheet()
    }
    function takeChecked(given: var): void {
        plan = planFrom(given)
        planSheet.offerAur(plan)
        settleAur()
    }
    function giveUpChecking(): void {
        plan = Object.assign({}, plan, { aurChecking: false, aurChecked: false })
        planSheet.revise(plan)
    }
    function choiceFailed(problem: string): void {
        continuing = false
        planSheet.running = false
        planSheet.problem = problem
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
            if (ok && typeof reply.job === "string")
                flow.startedJob = reply.job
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
        if (ended.stage === "done" && (ended.outcome?.not_started ?? []).length > 0)
            return `${ended.title} is installed, but its service didn't start.`
        if (ended.stage !== "done" || hookErrors.length === 0)
            return ""
        return `${changedWords}, but a step after it failed (${hookErrors.join(", ")}).`
    }
    function noticeOf(ended: var): string {
        if (ended.stage !== "done")
            return ""
        const pacnew = ended.outcome?.pacnew ?? 0
        const kept = pacnew > 0 ? `${Format.count(pacnew, "new settings file", "new settings files")} saved as .pacnew.` : ""
        const restart = ended.outcome?.restart === true ? restartWords : ""
        const joined = (ended.outcome?.joined ?? []).length > 0 ? `Log out and back in to finish setting up ${ended.title}.` : ""
        return [restart, joined, kept].filter(words => words !== "").join(" ")
    }

    Topic { id: jobTopic; name: flow.follows || flow.dismissing ? "store.job" : "" }

    AurRevision {
        id: revision
        onChecked: given => flow.takeChecked(given)
        onCheckFailed: flow.giveUpChecking()
        onChosen: given => flow.takeChosen(given)
        onChoiceFailed: problem => flow.choiceFailed(problem)
    }
    ConfirmDialog { id: holdsDialog }
    PlanSheet {
        id: planSheet
        onContinued: flow.planAccepted()
        onAurPicked: flow.settleAur()
        onDismissed: {
            flow.asked++
            flow.continuing = false
            revision.drop()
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
