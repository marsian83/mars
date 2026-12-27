pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: changes

    property bool shown: false
    property bool offered: true
    property bool changing: false
    property string jobNotice
    property string askedDevice
    property string askedChoice
    property var waitingAsk: null
    signal asked()
    signal failed(string problem)

    readonly property var drivers: driversTopic.data
    readonly property bool ready: driversTopic.ready
    readonly property var devices: drivers.devices ?? []
    readonly property var fixes: drivers.fixes ?? []
    readonly property bool laptop: drivers.laptop === true
    readonly property string offline: drivers.online === false ? "Connect to the internet to change drivers" : ""
    readonly property list<string> choiceLabels: labelsOf(devices)
    readonly property var job: flow.job
    readonly property bool jobRuns: flow.ourJobRuns
    readonly property var jobChoice: jobRuns ? choiceTitled(flow.job.title, devices) : null
    readonly property bool busy: changing || jobRuns
    readonly property bool turns: flow.turns || slowAsk.shown
    readonly property bool restartOffered: devices.some(device => (device.card?.actions ?? []).some(action => action.do === "restart"))
    readonly property string pageNotice: restartOffered ? jobNotice.replace(flow.restartWords, "").trim() : jobNotice
    readonly property string busyDevice: changing ? askedDevice : jobChoice?.device ?? ""
    readonly property string busyChoice: changing ? askedChoice : jobChoice?.choice ?? ""

    function labelsOf(listed: var): list<string> {
        const labels = []
        for (const device of listed) {
            for (const choice of device.choices ?? [])
                labels.push(choice.label)
        }
        return labels
    }
    function choiceTitled(title: string, listed: var): var {
        for (const device of listed) {
            const choice = (device.choices ?? []).find(choice => choice.label === title)
            if (choice)
                return { device: device.id, choice: choice.id }
        }
        return null
    }
    function deviceOf(id: string): var {
        return devices.find(device => device.id === id) ?? null
    }
    function works(device: string, choice: string): bool {
        return busyDevice === device && busyChoice === choice
    }
    function jobOf(device: string, choice: string): var {
        return works(device, choice) && jobRuns ? job : ({})
    }
    function stageOf(device: string, choice: string): string {
        return works(device, choice) ? Format.storeStage(jobOf(device, choice)) : ""
    }
    function blockedWords(working: bool, choice: var): string {
        if (turns && !working)
            return "Another driver change is under way"
        if (choice.unavailable)
            return choice.unavailable
        return choice.action === "install" ? offline : ""
    }
    function change(device: string, choice: var): void {
        if (busy)
            return
        asked()
        jobNotice = ""
        changing = true
        askedDevice = device
        askedChoice = choice.id
        const installs = choice.action === "install"
        waitingAsk = { args: { device: device, choice: choice.id }, kind: installs ? "install" : "remove" }
        askWhenFollowed()
    }
    function cancel(): void {
        Core.call("store.cancel", { job: flow.job.id }, Core.logged("drivers: cancel"))
    }
    function askWhenFollowed(): void {
        if (waitingAsk === null || !flow.followed)
            return
        const ask = waitingAsk
        flow.askWith("drivers.plan", ask.args, ask.kind, "")
        waitingAsk = null
    }
    function finish(): void {
        changing = false
        askedDevice = ""
        askedChoice = ""
        waitingAsk = null
    }
    function jobEnded(problem: string, notice: string): void {
        if (problem !== "")
            failed(problem)
        jobNotice = notice
        finish()
    }

    Pending { id: slowAsk; active: changes.waitingAsk !== null || flow.phase === "plans" }
    Topic { id: driversTopic; name: changes.shown || changes.changing ? "drivers" : "" }
    Connections {
        target: flow
        function onFollowedChanged(): void {
            changes.askWhenFollowed()
        }
    }
    PlanFlow {
        id: flow
        follows: (changes.shown && changes.offered) || changes.changing
        jobTitles: changes.choiceLabels
        changedWords: "The driver changed"
        onDropped: changes.finish()
        onOurJobEnded: (ended, problem, notice) => changes.jobEnded(problem, notice)
    }
}
