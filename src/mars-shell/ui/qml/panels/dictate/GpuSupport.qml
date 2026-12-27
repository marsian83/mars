pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: support

    required property bool seeing
    required property var gpu

    readonly property string title: "GPU support"
    readonly property bool offered: gpu !== null
    readonly property bool settingUp: gpu?.state === "setting_up"
    readonly property bool setUpFailed: gpu?.state === "failed"
    readonly property var job: flow.job
    readonly property bool runs: flow.ourJobRuns
    property bool installing: false
    property string failure
    property string notice

    function install(): void {
        if (installing)
            return
        installing = true
        failure = ""
        notice = ""
        flow.askWith("store.plan", { kind: "packages", title: support.title, install: support.gpu.packages ?? [] }, "install", "")
    }
    function setUpAgain(): void {
        Core.call("dictate.set_up_gpu", {}, Core.logged("dictation: set up GPU support again"))
    }
    function jobEnded(problem: string, jobNotice: string): void {
        installing = false
        failure = problem
        notice = jobNotice
    }
    function words(): string {
        if (settingUp)
            return "Setting up GPU support…"
        if (runs)
            return Format.storeStage(job)
        if (setUpFailed)
            return "Couldn't set up GPU support."
        if (failure !== "")
            return failure
        return "Install GPU support to make it quicker."
    }
    function progress(): real {
        const share = settingUp ? gpu.share : runs ? job.fraction : null
        return share === null || share === undefined ? -1 : share
    }

    visible: offered || notice !== ""
    width: parent ? parent.width : implicitWidth

    Header { first: true; text: "Speed" }
    Group {
        visible: support.offered
        width: parent.width
        SettingsRow {
            size: "tall"
            title: "Runs on the processor"
            sub: support.words()
            subError: (support.setUpFailed || support.failure !== "") && !support.runs && !support.settingUp
            trail: Component {
                ProgressButton {
                    label: support.setUpFailed ? "Try Again" : "Install"
                    busy: (support.installing && flow.turns) || support.runs || support.settingUp
                    progress: support.progress()
                    cancellable: support.runs && support.job.cancellable === true
                    onClicked: {
                        if (support.setUpFailed)
                            support.setUpAgain()
                        else
                            support.install()
                    }
                    onCancelled: Core.call("store.cancel", { job: support.job.id }, Core.logged("dictation: cancel GPU support"))
                }
            }
        }
    }
    Footer { visible: support.notice !== ""; text: support.notice }
    PlanFlow {
        id: flow
        follows: support.seeing || support.installing
        seeing: support.seeing
        jobTitles: [support.title]
        changedWords: "GPU support was installed"
        onDropped: support.installing = false
        onOurJobEnded: (ended, problem, notice) => support.jobEnded(problem, notice)
    }
}
