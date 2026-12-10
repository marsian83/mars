pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: flow

    required property Menu menu
    required property Toast toast

    readonly property var state: Engine.state
    readonly property string phase: state.phase ?? ""
    readonly property bool done: phase === "done"
    readonly property bool failed: phase === "failed" || (locked && Engine.failure.code !== undefined)
    readonly property bool critical: state.critical === true
    readonly property bool unfinished: phase === "unfinished"
    readonly property bool repairing: phase === "repairing"
    readonly property var repair: state.repair ?? null
    readonly property string repairTaskState: repair?.task?.status?.state ?? ""
    readonly property list<string> repairSteps: ["repair", "repairUnlock", "repairActions", "repairUndo", "repairReinstall", "repairTask"]
    readonly property bool inRepair: repairing || repairSteps.includes(step)
    property string restart: ""
    property bool terminalWanted: false
    property string repairDisk: ""
    readonly property var repairMars: (repair?.found ?? []).find(mars => mars.disk === (repair?.unlocked?.disk ?? repairDisk)) ?? null
    readonly property var logTargets: {
        const found = []
        for (const disk of disks) {
            if (!disk.removable && disk.transport !== "usb")
                continue
            for (const part of disk.partitions ?? []) {
                const fs = part.contents?.kind === "filesystem" ? part.contents.fs : ""
                if (["vfat", "exfat", "ext4"].includes(fs))
                    found.push({ path: part.path, name: part.contents.label ? `${part.contents.label} (${disk.model})` : `${disk.model} · ${part.path}` })
            }
        }
        return found
    }
    readonly property var disks: Engine.machine.disks ?? []
    readonly property bool scanned: Engine.machine.disks !== undefined

    readonly property var languages: Catalog.locales.length > 0 ? InstallerWords.languages.filter(entry => Catalog.locales.includes(entry.locale)) : InstallerWords.languages
    property string locale: InstallerWords.languages[0].locale
    readonly property var language: languages.find(entry => entry.locale === locale) ?? languages[0] ?? InstallerWords.languages[0]

    property string diskId: ""
    property string option: ""
    property real marsBytes: 0
    property bool encrypt: true
    property bool bitlockerTick: false
    property bool locked: false
    property real lockedAt: 0
    property real doneAt: 0

    property string keyboardId: language.keyboard
    readonly property var keyboard: Catalog.keyboards.find(entry => entry.id === keyboardId) ?? null

    property string fullName: ""
    property string userName: ""
    property bool userNameEdited: false
    property string password: ""
    property string passwordRepeat: ""
    readonly property string hostName: userName !== "" ? userName + InstallerWords.account.hostSuffix : ""

    property bool samePass: true
    property string passphrase: ""
    property string passphraseRepeat: ""
    property bool recoverySaved: false
    property bool recoveryAcked: false

    readonly property string detectedZone: Catalog.systemZone !== "" && Catalog.systemZone !== "UTC" ? Catalog.systemZone : ""
    property string zone: detectedZone !== "" ? detectedZone : language.zone

    property var copilotKey: null
    property string copilotMode: Host.dictationFits ? "dictation" : "right_ctrl"
    property var recentKeys: []
    property real copilotDownAt: 0

    readonly property var themes: Catalog.themes
    property string themeId: themes.length > 0 ? themes[0].id : ""
    readonly property var theme: themes.find(entry => entry.id === themeId) ?? null

    readonly property list<string> steps: inRepair ? repairSteps
        : (unfinished || step === "unfinished" ? ["unfinished"] : [])
          .concat(["hello", "disk", "confirm", "keyboard", "account"])
          .concat(encrypt ? ["passphrase", "recovery"] : [], ["wifi", "zone", "copilot", "look", "review", "finish"])
    property string step: "hello"
    readonly property int index: Math.max(0, steps.indexOf(step))
    property int furthest: 0
    readonly property int firstOpen: inRepair || unfinished ? 0 : locked ? steps.indexOf("keyboard") : steps.indexOf("hello")
    readonly property string repairBackTo: step === "repair" ? (repair?.looking ? "" : "leave")
        : step === "repairUnlock" ? "repair"
        : step === "repairUndo" || step === "repairReinstall" ? "repairActions"
        : step === "repairTask" && repairTaskState !== "running" && restart !== "asked" ? "repairActions"
        : ""
    readonly property bool canBack: inRepair ? repairBackTo !== "" : index > firstOpen && step !== "finish"
    readonly property bool dotted: !inRepair && index >= steps.indexOf("disk") && step !== "finish"
    readonly property int dotOffset: steps.indexOf("hello")
    signal moved(string to, bool forward)

    function go(to: string): void {
        const at = steps.indexOf(to)
        if (at < firstOpen || to === step)
            return
        const forward = at > index
        step = to
        furthest = Math.max(furthest, at)
        moved(to, forward)
    }
    function forward(): void {
        if (index + 1 < steps.length)
            go(steps[index + 1])
    }
    function back(): void {
        if (inRepair) {
            if (repairBackTo === "leave")
                leaveRepair()
            else if (repairBackTo !== "")
                go(repairBackTo)
            return
        }
        if (canBack)
            go(steps[index - 1])
    }
    function jump(to: string, forward: bool): void {
        step = to
        furthest = index
        moved(to, forward)
    }
    function reachable(at: int): bool {
        return at >= firstOpen && at <= furthest && steps[at] !== "finish" && !(locked && steps[at] === "confirm")
    }

    function answer(kind: string, fields: var, done: var): void {
        Engine.send("answer", { answer: Object.assign({ kind: kind }, fields) }, done)
    }
    function chooseLanguage(locale: string): void {
        flow.locale = locale
        keyboardId = language.keyboard
        if (detectedZone === "")
            zone = language.zone
    }
    function chooseTheme(id: string): void {
        themeId = id
    }
    function leaveUnfinished(): void {
        go(done || failed ? "finish" : "hello")
        furthest = index
    }
    function sendRepair(action: var, settled: var): void {
        Engine.send("repair", { action: action }, (ok, reply) => {
            if (!ok)
                flow.toast.offer(InstallerCodeWords.replyWords(reply))
            if (settled)
                settled(ok)
        })
    }
    function startRepair(): void {
        restart = ""
        sendRepair({ kind: "start" }, null)
    }
    function leaveRepair(): void {
        sendRepair({ kind: "leave" }, null)
    }
    function orderRepair(action: var, settled: var): void {
        restart = action.when === "now" ? "whenDone" : ""
        sendRepair(action, ok => {
            settled()
            if (ok)
                flow.go("repairTask")
        })
    }
    function askRestart(): void {
        restart = "asked"
        Engine.send("restart", {}, (ok, reply) => {
            if (ok)
                return
            flow.restart = ""
            flow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
    }
    function openTerminal(settled: var): void {
        sendRepair({ kind: "open_terminal" }, ok => {
            settled()
            if (!ok)
                return
            flow.terminalWanted = true
            flow.runWantedTerminal()
        })
    }
    function runWantedTerminal(): void {
        const argv = repair?.terminal?.argv ?? []
        if (!terminalWanted || argv.length === 0)
            return
        terminalWanted = false
        RepairTerminal.run(argv)
    }
    function repairPlace(): string {
        return repair?.task ? "repairTask" : repair?.unlocked ? "repairActions" : "repair"
    }
    function saveLogFrom(button: Item): void {
        if (logTargets.length === 0) {
            toast.offer(InstallerWords.finish.noStick)
            Engine.send("rescan", {}, null)
            return
        }
        menu.under(button, logTargets.map(target => [target.name, () => flow.saveLog(target)]), InstallerWords.finish.saveTo)
    }
    function saveLog(target: var): void {
        Engine.send("save_log", { to: target.path }, ok => {
            flow.toast.offer(ok ? InstallerWords.finish.logSaved(target.name) : InstallerWords.finish.logFailed)
        })
    }
    function lock(): void {
        locked = true
        lockedAt = Date.now()
    }

    function evdevCode(event: var): int {
        return event.nativeScanCode - Tokens.xkbKeycodeOffset
    }
    function largestGap(keys: var): int {
        let gap = 1
        for (let at = 1; at < keys.length; ++at)
            gap = Math.max(gap, keys[at].at - keys[at - 1].at)
        return gap
    }
    function keyDown(event: var): void {
        if (step !== "copilot" || event.isAutoRepeat)
            return
        const now = Date.now()
        const code = evdevCode(event)
        recentKeys = recentKeys.filter(key => now - key.at <= Tokens.installerCopilotBurstMs).concat([{ code: code, at: now }])
        if (code !== Tokens.copilotTriggerCode)
            return
        event.accepted = true
        const burst = recentKeys.filter(key => Tokens.keyboardModifierCodes.includes(key.code) || key === recentKeys[recentKeys.length - 1])
        copilotDownAt = now
        copilotKey = {
            version: Tokens.installerCopilotRecord,
            device: LiveKeyboard.copilotDevice,
            press: burst.map(key => key.code),
            holds: false,
            burst_ms: largestGap(burst)
        }
    }
    function keyUp(event: var): void {
        if (step !== "copilot" || event.isAutoRepeat || evdevCode(event) !== Tokens.copilotTriggerCode || !copilotKey)
            return
        event.accepted = true
        copilotKey = Object.assign({}, copilotKey, { holds: Date.now() - copilotDownAt > Tokens.installerCopilotHoldMs })
    }

    onThemeChanged: if (theme) Look.show(theme.colors, theme.dark)
    onKeyboardChanged: if (keyboard) LiveKeyboard.use(keyboard.layout, keyboard.variant)
    onCriticalChanged: if (critical) toast.offer(InstallerWords.critical)
    onUnfinishedChanged: {
        if (unfinished)
            go("unfinished")
        else if (step === "unfinished" && !repairing)
            leaveUnfinished()
    }
    onRepairingChanged: {
        if (repairing && !repairSteps.includes(step))
            jump(repairPlace(), true)
        else if (!repairing && repairSteps.includes(step))
            jump(unfinished ? "unfinished" : "hello", false)
    }
    onRepairChanged: runWantedTerminal()
    onRepairTaskStateChanged: if (repairTaskState === "done" && restart === "whenDone") askRestart()
    onFailedChanged: if (failed) go("finish")
    onDoneChanged: if (done && doneAt === 0) doneAt = Date.now()
    onStepsChanged: if (!steps.includes(step) && !repairing) step = steps[Math.min(index, steps.length - 1)]
    Component.onCompleted: {
        if (theme)
            Look.show(theme.colors, theme.dark)
        if (unfinished)
            go("unfinished")
        else if (repairing)
            go(repairPlace())
    }
}
