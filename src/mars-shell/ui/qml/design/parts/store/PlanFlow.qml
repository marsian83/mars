pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: flow

    property bool seeing: false
    property bool follows: true
    property int asked: 0
    property var plan: null

    readonly property var job: jobTopic.data
    readonly property bool followed: jobTopic.ready
    readonly property bool jobEnded: ["done", "failed", "canceled"].includes(job.stage ?? "")
    readonly property bool endSaysNothing: job.stage === "canceled" || job.error?.code === "canceled"
                                           || (job.stage === "done" && job.outcome?.restart !== true
                                               && (job.outcome?.hook_errors ?? []).length === 0
                                               && (job.outcome?.pacnew ?? 0) === 0)
    readonly property bool dismissNow: jobEnded && endSaysNothing && seeing

    onDismissNowChanged: if (dismissNow) dismissEndedJob()

    signal dropped()

    function ask(kind: string, id: string): void {
        StorePlanning.id = kind === "install" ? id : ""
        if (kind === "update_all" || kind === "repair")
            planSheet.wait(kind)
        askWith("store.plan", id === "" ? { kind: kind } : { kind: kind, id: id }, kind, "")
    }
    function askWith(verb: string, args: var, kind: string, note: string): void {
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
            firstAur: given.first_aur ?? [], news: given.news ?? [], newsChecked: given.news_checked !== false
        }
    }
    function needsPlanSheet(): bool {
        return plan.kind === "update_all" || plan.kind === "repair" || plan.systemFirst !== null
            || plan.news.length > 0 || !plan.enoughSpace
    }
    function planned(): void {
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
        if (jobEnded)
            Core.call("store.dismiss", { job: job.id }, Core.logged("store: dismiss a finished job"))
    }

    Topic { id: jobTopic; name: flow.follows ? "store.job" : "" }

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
