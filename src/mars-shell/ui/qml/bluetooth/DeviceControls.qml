pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: controls

    required property var row
    required property real maxHeight
    property bool introduces: false
    property var device: null
    property string asked
    property bool fetched: false
    property string problem
    property string notice
    property bool switching: false

    readonly property bool seen: OnScreen.shown
    readonly property var product: device?.product ?? null
    readonly property string intro: introduces ? product?.intro ?? "" : ""
    readonly property var handedDevice: product ? Object.assign({}, device, { product: Object.assign({}, product, { intro: intro }) }) : device
    readonly property string productName: product?.name ?? ""
    readonly property string extensionId: product?.extension ?? ""
    readonly property string pkg: extensionId !== "" ? `pkg:mars-ext-${extensionId}` : ""
    readonly property var extensions: installed.data.installed ?? []
    readonly property var extension: extensions.find(each => each.id === extensionId) ?? null
    readonly property string extensionName: extension?.name ?? ""
    readonly property bool turnedOn: extension?.on === true
    readonly property var part: turnedOn ? (extension?.parts ?? []).find(each => each.layer === "device") ?? null : null
    readonly property bool pageFailed: extensionPage.status === Loader.Error
    readonly property bool installing: asked !== "" && asked === pkg
    readonly property bool turns: installing && flow.turns
    readonly property bool jobRuns: installing && flow.ourJobRuns
    readonly property real progress: jobRuns ? flow.job.fraction ?? -1 : -1
    readonly property string shows: shownNow()

    function shownNow(): string {
        if (part !== null)
            return "page"
        if (installing)
            return "get"
        if (extension !== null)
            return turnedOn ? "bare" : "off"
        return fetched || (installed.ready && extensionId !== "") ? "get" : ""
    }
    function words(): string {
        if (problem !== "")
            return problem
        if (turns)
            return (jobRuns ? Format.storeStage(flow.job) : "") || "Installing"
        if (pageFailed)
            return `The ${extensionName} extension couldn't show its settings.`
        if (shows === "off")
            return `The ${extensionName} extension is off.`
        if (shows === "bare")
            return `The ${extensionName} extension has no settings for ${productName}.`
        if (fetched)
            return notice !== "" ? notice : `Installed. ${productName} settings show here once the extension starts.`
        return `${productName} settings come with its extension.`
    }
    function install(): void {
        if (installing)
            return
        problem = ""
        asked = pkg
        flow.ask("install", pkg)
    }
    function cancelInstall(): void {
        Core.call("store.cancel", { job: flow.job.id }, Core.logged("bluetooth: cancel an extension's install"))
    }
    function installEnded(ended: var, jobProblem: string, jobNotice: string): void {
        const shown = installing
        asked = ""
        if (!shown)
            return
        problem = jobProblem
        notice = jobNotice
        fetched = ended.stage === "done" && extension === null
    }
    function turnOn(): void {
        problem = ""
        switching = true
        Core.call("ext.switch", { id: extensionId, on: true }, (ok, reply) => {
            controls.switching = false
            if (!ok)
                controls.problem = Format.failure(reply)
        })
    }

    onRowChanged: if (row) device = row
    onPkgChanged: {
        problem = ""
        notice = ""
        fetched = false
    }
    onExtensionChanged: if (extension !== null) fetched = false

    Topic { id: installed; name: "ext" }
    PlanFlow {
        id: flow
        follows: (controls.seen && controls.shows === "get") || controls.asked !== ""
        seeing: controls.seen
        ownsEveryJob: false
        changedWords: "The extension was installed"
        onDropped: controls.asked = ""
        onOurJobEnded: (ended, problem, notice) => controls.installEnded(ended, problem, notice)
    }

    ScrollBox {
        width: parent.width
        maxHeight: controls.maxHeight
        visible: controls.shows === "page" && !controls.pageFailed
        Loader {
            id: extensionPage
            readonly property url file: controls.seen && controls.part !== null ? Shell.fileUrl(controls.part.file) : ""
            width: parent.width
            asynchronous: true
            onFileChanged: {
                if (file.toString() === "")
                    source = ""
                else
                    setSource(file, { device: Qt.binding(() => controls.handedDevice) })
            }
            onStatusChanged: {
                if (status === Loader.Error)
                    Shell.log(`${controls.extensionId}: its device page couldn't be loaded (the QML warning above says why)`)
            }
        }
    }

    EmptyState {
        visible: controls.shows !== "" && (controls.shows !== "page" || controls.pageFailed)
        tone: controls.problem !== "" || controls.pageFailed ? "danger" : "empty"
        picture: !!controls.product?.picture ? productPicture : null
        text: controls.words()
        actions: [
            ProgressButton {
                objectName: "bluetooth.controls.get"
                visible: controls.shows === "get" && !controls.fetched
                primary: true
                label: "Get"
                busy: controls.turns
                progress: controls.progress
                cancellable: controls.jobRuns && flow.job.cancellable === true
                onClicked: controls.install()
                onCancelled: controls.cancelInstall()
            },
            Button {
                objectName: "bluetooth.controls.turn_on"
                visible: controls.shows === "off"
                enabled: !controls.switching
                kind: "primary"
                text: "Turn On"
                onClicked: controls.turnOn()
            }
        ]
    }

    Component {
        id: productPicture
        DevicePicture {
            width: Tokens.devicePicture
            height: Tokens.devicePicture
            picture: controls.product?.picture ?? ""
            intro: controls.intro
            replays: true
            subject: controls.product?.id ?? ""
        }
    }
}
