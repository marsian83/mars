pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: installerFlow

    required property Menu menu
    required property Toast toast

    readonly property var state: Engine.state
    readonly property string phase: state.phase ?? ""
    readonly property var failure: state.failure ?? null
    readonly property bool failed: phase === "failed" || (failure !== null && phase !== "unfinished" && phase !== "repairing")
    readonly property bool done: phase === "done"
    readonly property bool critical: state.critical === true
    readonly property bool unfinished: phase === "unfinished"
    readonly property bool repairing: phase === "repairing"
    readonly property list<string> afterConfirm: ["committing", "asking", "writing", "applying", "checking", "firmware_entry", "finalizing"]
    readonly property var plan: Engine.plan.plan ?? null
    readonly property real plannedMarsBytes: (plan?.partitions ?? []).find(part => part.role === "root")?.size_bytes ?? 0
    readonly property var plannedShrink: plan?.beside?.shrink ?? null
    readonly property var shrunkPart: plannedShrink ? (disks.find(entry => entry.id === plan.disk)?.partitions ?? []).find(part => part.number === plannedShrink.partition) ?? null : null
    readonly property string shrunkName: !plannedShrink ? "" : shrunkPart ? InstallerCodeWords.contentsName(shrunkPart) : plannedShrink.path
    readonly property var values: state.answer_values ?? ({})
    readonly property bool locked: afterConfirm.includes(phase) || ((done || phase === "failed") && plan !== null)
    readonly property bool encrypting: locked && plan ? plan.encrypt === true : encrypt
    readonly property string away: Engine.refusedHello.code !== undefined ? "refused"
        : !Engine.connected ? (everConnected ? "lost" : "")
        : Engine.elsewhere ? "elsewhere" : ""
    property bool everConnected: false
    property bool placed: false

    readonly property var disks: Engine.machine.disks ?? []
    readonly property bool scanned: Engine.machine.disks !== undefined
    readonly property bool secureBoot: Engine.machine.secure_boot === true
    readonly property var logTargets: Engine.logTargets.map(target => ({ device: target.device,
                                                                         name: InstallerWords.finish.target(target.label ?? "", target.device, Format.bytes(target.size_bytes)) }))

    readonly property var languages: Catalog.locales.length > 0 ? InstallerWords.languages.filter(entry => Catalog.locales.includes(entry.locale)) : InstallerWords.languages
    property string locale: InstallerWords.languages[0].locale
    readonly property var language: languages.find(entry => entry.locale === locale) ?? languages[0] ?? InstallerWords.languages[0]

    property string diskId: ""
    property string option: ""
    property real marsBytes: 0
    property bool encrypt: true
    property bool bitlockerTick: false
    property real lockedAt: 0
    property real doneAt: 0

    property string keyboardId: language.keyboard
    readonly property var keyboard: Catalog.keyboards.find(entry => entry.id === keyboardId) ?? null

    property string fullName: ""
    property string userName: ""
    property bool userNameEdited: false
    property string hostName: ""
    property real namesAsked: -1
    property string password: ""
    property string passwordRepeat: ""

    property bool samePass: true
    property string passphrase: ""
    property string passphraseRepeat: ""
    property bool warnedWeak: false
    property bool warnedUntypable: false
    property var strength: ({})
    property real strengthAsked: -1
    property bool recoverySaved: false

    readonly property string detectedZone: Catalog.systemZone !== "" && Catalog.systemZone !== "UTC" ? Catalog.systemZone : ""
    property string zone: detectedZone !== "" ? detectedZone : language.zone

    readonly property InstallerCopilotKey copilot: InstallerCopilotKey {
        listening: installerFlow.step === "copilot"
    }

    readonly property var themes: Catalog.themes
    property string themeId: themes.length > 0 ? themes[0].id : ""
    readonly property var theme: themes.find(entry => entry.id === themeId) ?? null

    function chooseTheme(id) {
        themeId = id
    }

    readonly property InstallerAnswers answers: InstallerAnswers {
        flow: installerFlow
    }
    readonly property InstallerRepairFlow repairs: InstallerRepairFlow {
        flow: installerFlow
    }
    property string asking: ""
    property var problems: ({})
    readonly property string busyWith: state.busy ?? ""
    readonly property bool waiting: asking !== "" || busyWith !== ""
    readonly property bool cancelOffered: locked && state.can_cancel === true && !failed && !done

    readonly property list<string> repairSteps: ["repair", "repairUnlock", "repairActions", "repairUndo", "repairReinstall", "repairTask"]
    readonly property bool inRepair: repairing || repairSteps.includes(step)
    readonly property list<string> steps: inRepair ? repairSteps
        : (unfinished || step === "unfinished" ? ["unfinished"] : [])
          .concat(["hello", "disk", "confirm", "keyboard", "account"])
          .concat(encrypting ? ["passphrase", "recovery"] : [], InstallerWifi.present ? ["wifi"] : [], ["zone", "copilot"],
                  themes.length > 0 ? ["look"] : [], ["review", "finish"])
    readonly property var asked: [["keyboard", ["keyboard"]], ["account", ["user", "hostname"]], ["passphrase", ["disk_passphrase"]],
                                  ["recovery", ["recovery_key_saved"]], ["wifi", ["wifi"]], ["zone", ["timezone"]],
                                  ["copilot", ["copilot_key"]], ["look", ["theme"]]]
    property string step: "hello"
    readonly property int index: Math.max(0, steps.indexOf(step))
    readonly property int firstOpen: inRepair || unfinished ? 0 : locked ? steps.indexOf("keyboard") : steps.indexOf("hello")
    readonly property int furthest: locked ? Math.max(index, steps.indexOf(firstAsked(state.needs ?? []))) : index
    readonly property bool canBack: inRepair ? repairs.backTo !== "" : index > firstOpen && step !== "finish" && step !== "away"
    readonly property bool dotted: !inRepair && step !== "away" && index >= steps.indexOf("disk") && step !== "finish"
    readonly property int dotOffset: steps.indexOf("hello")
    signal moved(string to, bool forward)

    function go(to: string): void {
        const at = steps.indexOf(to)
        if (at < firstOpen || to === step)
            return
        const forward = at > index
        step = to
        moved(to, forward)
    }
    function jump(to: string): void {
        if (to === step)
            return
        const forward = step === "away" || steps.indexOf(to) >= index
        step = to
        moved(to, forward)
    }
    function forward(): void {
        if (index + 1 < steps.length)
            go(steps[index + 1])
    }
    function next(): void {
        if (index + 1 < steps.length)
            leaveTo(steps[index + 1])
    }
    function back(): void {
        if (waiting || !canBack)
            return
        const to = inRepair ? repairs.backTo : steps[index - 1]
        refill(step)
        setProblem(step, "")
        if (to === "leave")
            repairs.leave()
        else
            go(to)
    }
    function reachable(at: int): bool {
        return at >= firstOpen && at <= furthest && steps[at] !== "finish" && !(locked && steps[at] === "confirm")
    }
    function pick(at: int): void {
        if (reachable(at))
            leaveTo(steps[at])
    }
    function leaveTo(to: string): void {
        if (waiting || to === step)
            return
        if (answers.stranded(step)) {
            setProblem(step, InstallerWords.account.passwordAgain)
            return
        }
        const pending = answers.unsent(step)
        if (pending.length === 0)
            go(to)
        else
            sendAnswers(step, pending, 0, () => installerFlow.go(to))
    }
    function sendAnswers(from: string, list: var, at: int, then: var): void {
        ask(from, "answer", { answer: list[at] }, () => {
            if (at + 1 < list.length) {
                installerFlow.sendAnswers(from, list, at + 1, then)
                return
            }
            installerFlow.answerTaken(from)
            if (installerFlow.step === from)
                then()
        })
    }
    function answerTaken(from: string): void {
        if (from === "account") {
            password = ""
            passwordRepeat = ""
            strength = ({})
            warnedWeak = false
        } else if (from === "passphrase") {
            passphrase = ""
            passphraseRepeat = ""
            warnedWeak = false
            warnedUntypable = false
            strength = ({})
        }
    }
    function request(from: string, type: string, args: var, to: string): void {
        ask(from, type, args, () => {
            if (to !== "" && installerFlow.step === from)
                installerFlow.go(to)
        })
    }
    function ask(from: string, type: string, args: var, accepted: var): void {
        asking = from
        setProblem(from, "")
        Engine.send(type, args, (ok, reply) => {
            installerFlow.asking = ""
            if (ok)
                accepted(reply)
            else
                installerFlow.refused(from, reply)
        })
    }
    function saveRecoveryKey(from: string): void {
        ask(from, "recovery_key_saved", {}, () => {
            Engine.forgetRecoveryKey()
            if (installerFlow.step === from)
                installerFlow.forward()
        })
    }
    function refused(from: string, reply: var): void {
        const missing = reply?.refused?.code === "answers_missing" ? reply.refused.needs ?? [] : []
        const to = missing.length > 0 ? firstAsked(missing) : from
        setProblem(to, InstallerCodeWords.replyWords(reply))
        if (to !== from)
            go(to)
    }
    function setProblem(at: string, words: string): void {
        if ((problems[at] ?? "") !== words)
            problems = Object.assign({}, problems, { [at]: words })
    }
    function firstAsked(needs: var): string {
        const open = needs.map(need => need.kind ?? need.need)
        const found = asked.find(([at, wants]) => installerFlow.steps.includes(at) && wants.some(want => open.includes(want)))
        return found ? found[0] : "review"
    }
    function placeFor(): string {
        switch (phase) {
        case "unfinished":
            return "unfinished"
        case "repairing":
            return repairs.place()
        case "booting":
        case "scanning":
        case "reviewing":
            return state.answers?.language?.state === "valid" ? "disk" : "hello"
        case "done":
        case "failed":
            return "finish"
        }
        const open = firstAsked(state.needs ?? [])
        return failed || (state.finish_pressed && open === "review") ? "finish" : open
    }
    function place(): void {
        placed = true
        for (const at of ["hello", "keyboard", "account", "passphrase", "zone", "look"])
            refill(at)
        jump(placeFor())
    }
    function refill(at: string): void {
        switch (at) {
        case "hello":
            if (languages.some(entry => entry.locale === values.locale))
                locale = values.locale
            return
        case "keyboard":
            refillKeyboard()
            return
        case "account":
            refillAccount()
            return
        case "passphrase":
            answerTaken("passphrase")
            if (state.answers?.disk_passphrase !== undefined)
                samePass = state.passphrase_same_as_login === true
            return
        case "zone":
            if (values.zone)
                zone = values.zone
            return
        case "look":
            if (values.theme)
                themeId = values.theme
            return
        }
    }
    function refillKeyboard(): void {
        const held = values.keyboard ?? null
        const listed = held ? Catalog.keyboards.find(entry => entry.layout === held.layout && entry.variant === (held.variant ?? "")) : null
        if (listed && listed.id !== keyboardId)
            chooseKeyboard(listed.id)
    }
    function refillAccount(): void {
        answerTaken("account")
        if (values.user) {
            fullName = values.user.full_name ?? ""
            userName = values.user.name
        }
        if (values.hostname)
            hostName = values.hostname
    }
    function settle(): void {
        if (!placed && away === "" && Engine.inControl && phase !== "")
            place()
    }
    function forgetSecrets(): void {
        answerTaken("account")
        answerTaken("passphrase")
    }

    function chooseLanguage(locale: string): void {
        installerFlow.locale = locale
        chooseKeyboard(language.keyboard)
        if (detectedZone === "")
            zone = language.zone
    }
    function chooseKeyboard(id: string): void {
        keyboardId = id
        if (keyboard)
            LiveKeyboard.use(keyboard.layout, keyboard.variant)
    }
    function nameAccount(): void {
        const asked = Engine.send("suggest_names", { full_name: userNameEdited ? userName : fullName.trim() }, (ok, reply) => {
            if (!ok || reply.id !== installerFlow.namesAsked)
                return
            if (!installerFlow.userNameEdited)
                installerFlow.userName = reply.data?.username ?? ""
            installerFlow.hostName = reply.data?.hostname ?? ""
        })
        namesAsked = asked
    }
    function measure(): void {
        if (!samePass && passphrase === "")
            return
        const asked = Engine.send("check_passphrase", samePass ? { same_as_login: true } : { value: passphrase }, (ok, reply) => {
            if (ok && reply.id === installerFlow.strengthAsked)
                installerFlow.strength = reply.data ?? ({})
        })
        strengthAsked = asked
    }
    function tryMars(): void {
        Engine.send("try_mars", {}, (ok, reply) => {
            if (!ok)
                installerFlow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
    }
    function takeOver(): void {
        Engine.send("take_control", {}, (ok, reply) => {
            if (!ok)
                installerFlow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
    }
    function leaveUnfinished(): void {
        jump(done || failed ? "finish" : "hello")
    }

    function saveLogFrom(button: Item): void {
        if (logTargets.length === 0) {
            toast.offer(InstallerWords.finish.noStick)
            Engine.send("rescan", {}, null)
            return
        }
        menu.under(button, logTargets.map(target => [target.name, () => installerFlow.saveLog(target)]), InstallerWords.finish.saveTo)
    }
    function saveLog(target: var): void {
        Engine.send("save_log", { to: target.device }, ok => {
            installerFlow.toast.offer(ok ? InstallerWords.finish.logSaved(target.name) : InstallerWords.finish.logFailed)
        })
    }
    function cancelFrom(button: Item): void {
        menu.confirm(button, InstallerWords.cancel.verb, InstallerWords.cancel.heading, () => installerFlow.request(installerFlow.step, "cancel", {}, ""))
    }
    function sendFinal(type: string): void {
        Engine.send(type, {}, (ok, reply) => {
            if (!ok)
                installerFlow.toast.offer(InstallerCodeWords.replyWords(reply))
        })
    }

    readonly property Connections engineLink: Connections {
        target: Engine
        function onConnectedChanged(): void {
            if (Engine.connected)
                installerFlow.everConnected = true
        }
        function onControlChanged(): void {
            installerFlow.settle()
        }
    }
    onAwayChanged: {
        if (away === "") {
            settle()
            return
        }
        placed = false
        jump("away")
    }
    onPhaseChanged: settle()
    onThemeChanged: if (theme) Look.show(theme.colors, theme.dark)
    onCriticalChanged: if (critical) toast.offer(InstallerWords.critical)
    onBusyWithChanged: if (InstallerWords.busy[busyWith]) toast.offer(InstallerWords.busy[busyWith])
    onLockedChanged: {
        if (locked && lockedAt === 0)
            lockedAt = Date.now()
        else if (!locked && placed && !failed)
            place()
    }
    onUnfinishedChanged: {
        if (!placed)
            return
        if (unfinished)
            jump("unfinished")
        else if (step === "unfinished" && !repairing)
            leaveUnfinished()
    }
    onRepairingChanged: {
        if (!placed)
            return
        if (repairing && !repairSteps.includes(step))
            jump(repairs.place())
        else if (!repairing && repairSteps.includes(step))
            jump(unfinished ? "unfinished" : "hello")
    }
    onFailedChanged: {
        if (!placed)
            return
        if (!failed) {
            place()
            return
        }
        forgetSecrets()
        jump("finish")
    }
    onDoneChanged: {
        if (!done)
            return
        if (doneAt === 0)
            doneAt = Date.now()
        forgetSecrets()
        Engine.forgetRecoveryKey()
    }
    Component.onCompleted: if (theme) Look.show(theme.colors, theme.dark)
}
