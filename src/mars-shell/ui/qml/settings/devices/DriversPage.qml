pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property bool seen: OnScreen.shown
    readonly property var drivers: driversTopic.data
    readonly property var groups: drivers.groups ?? []
    readonly property var trial: drivers.trial ?? null
    readonly property var off: drivers.off ?? null
    readonly property string offline: drivers.online === false ? "Connect to the internet to change drivers" : ""
    readonly property var groupNames: ({ graphics: "Graphics", network: "Wi-Fi & Bluetooth", sound: "Sound", processor: "Processor" })
    readonly property string darkScreenNote: "After the restart you'll be asked to keep it. If the screen stays dark, restart once more and Mars goes back to the built-in driver."
    property bool changing: false
    property bool keeping: false
    property string jobNotice
    property string askedDevice
    property string askedChoice
    property var waitingAsk: null

    readonly property list<string> choiceLabels: groups.flatMap(group => (group.devices ?? []).flatMap(device => (device.choices ?? []).map(choice => choice.label)))
    readonly property bool jobRuns: flow.ourJobRuns
    readonly property var jobChoice: jobRuns ? choiceTitled(flow.job.title, groups) : null
    readonly property bool busy: changing || jobRuns
    readonly property string busyDevice: changing ? askedDevice : jobChoice?.device ?? ""
    readonly property string busyChoice: changing ? askedChoice : jobChoice?.choice ?? ""

    function choiceTitled(title: string, listed: var): var {
        for (const group of listed) {
            for (const device of group.devices ?? []) {
                const choice = (device.choices ?? []).find(choice => choice.label === title)
                if (choice)
                    return { device: device.id, choice: choice.id }
            }
        }
        return null
    }
    function change(device: string, choice: var, graphics: bool): void {
        showFailure("", "")
        jobNotice = ""
        changing = true
        askedDevice = device
        askedChoice = choice.id
        const installs = choice.action === "install"
        waitingAsk = { args: { device: device, choice: choice.id }, kind: installs ? "install" : "remove",
                       note: installs && graphics ? darkScreenNote : "" }
        askWhenFollowed()
    }
    function askWhenFollowed(): void {
        if (waitingAsk === null || !flow.followed)
            return
        const ask = waitingAsk
        waitingAsk = null
        flow.askWith("drivers.plan", ask.args, ask.kind, ask.note)
    }
    function goBack(): void {
        change(trial.device, { id: "builtin", action: "remove" }, true)
    }
    function keep(): void {
        keeping = true
        run("drivers.keep", {}, () => page.keeping = false)
    }
    function finish(): void {
        changing = false
        askedDevice = ""
        askedChoice = ""
        waitingAsk = null
    }
    function jobEnded(problem: string, notice: string): void {
        if (problem !== "")
            showFailure("drivers.job", problem)
        jobNotice = notice
        finish()
    }
    function offWords(): string {
        switch (off?.why) {
        case "unkept": return "Mars went back to the built-in driver because NVIDIA's driver wasn't kept after a restart."
        case "session_failed": return "Mars went back to the built-in driver because the desktop couldn't start with NVIDIA's driver."
        case "no_module": return `Mars went back to the built-in driver because NVIDIA's driver isn't built for ${off.kernel ?? "the new kernel"}.`
        case "by_hand": return "It was turned off from a terminal. mars-drivers on turns it back on."
        }
        return ""
    }

    Topic { id: driversTopic; name: page.seen ? "drivers" : "" }
    Connections {
        target: flow
        function onFollowedChanged(): void {
            page.askWhenFollowed()
        }
    }
    aside: PlanFlow {
        id: flow
        follows: page.seen || page.changing
        jobTitles: page.choiceLabels
        changedWords: "The driver changed"
        onDropped: page.finish()
        onOurJobEnded: (ended, problem, notice) => page.jobEnded(problem, notice)
    }

    listShown: driversTopic.ready

    Gap {}
    PageNote { text: page.drivers.summary ?? "" }
    PageNote { visible: page.jobNotice !== ""; text: page.jobNotice }

    Header { text: "Trying a driver"; above: Tokens.groupGap; visible: page.trial !== null }
    SettingsGroup {
        visible: page.trial !== null
        SettingsRow {
            readonly property bool started: page.trial?.bound === true
            title: started ? "Trying NVIDIA's driver. Keep it?" : "NVIDIA's driver didn't start."
            sub: started ? "Go back returns to the built-in driver." : "Go back returns to the built-in driver. Nothing else changes."
            titleLines: 2
            trail: Component {
                Row {
                    spacing: Tokens.controlGap
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        text: "Go back"
                        filled: true
                        enabled: !page.busy && !page.keeping
                        onClicked: page.goBack()
                    }
                    Button {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: page.trial?.bound === true
                        kind: "primary"
                        text: "Keep"
                        enabled: !page.busy && !page.keeping
                        onClicked: page.keep()
                    }
                }
            }
        }
    }

    Header { text: "NVIDIA's driver is off"; above: Tokens.groupGap; visible: page.off !== null }
    PageNote { visible: page.off !== null; text: page.offWords() }

    Repeater {
        model: page.groups.length
        Column {
            id: section
            required property int index
            readonly property var group: page.groups[index] ?? ({})
            readonly property var devices: group.devices ?? []
            width: page.contentWidth
            Header { text: page.groupNames[section.group.kind] ?? ""; above: Tokens.groupGap }
            SettingsGroup {
                Repeater {
                    model: section.devices.length
                    DriverRow {
                        required property int index
                        readonly property bool mine: page.busyDevice === (device.id ?? "")
                        device: section.devices[index] ?? ({})
                        accordion: rowAccordion
                        changing: page.busy
                        busyChoice: mine ? page.busyChoice : ""
                        job: mine && page.jobRuns ? flow.job : ({})
                        offline: page.offline
                        onChangeAsked: choice => page.change(device.id, choice, section.group.kind === "graphics")
                        onCancelAsked: Core.call("store.cancel", { job: flow.job.id }, Core.logged("drivers: cancel"))
                    }
                }
            }
        }
    }

    RowAccordion {
        id: rowAccordion
        box: page.scroller
    }
}
