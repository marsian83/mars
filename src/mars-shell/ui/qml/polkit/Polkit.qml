pragma ComponentBehavior: Bound
import QtQuick

Sheet {
    id: polkit
    name: "polkit"
    systemModal: true
    property bool previewing: false
    readonly property var asked: prompts.list.find(p => p.kind === "auth") ?? null
    readonly property var request: asked ?? (previewing ? preview.request : null)
    readonly property bool keyring: !!request && request.source === "keyring"
    readonly property var gnupg: !!request && request.source === "gnupg" ? gnupgWords.byPurpose[request.purpose] ?? gnupgWords.byPurpose.passphrase : null
    readonly property bool messaging: !!gnupg && request?.purpose === "message"
    readonly property bool confirming: !!request && request.confirm === true
    readonly property bool asking: !held && !!request && request.phase === "asking"
    readonly property bool touching: !!request && request.phase === "touching"
    readonly property var ask: asking && !confirming ? request.ask : null
    readonly property string askKey: ask ? JSON.stringify([request?.id, request?.purpose, request?.message, request?.failed, ask]) : ""
    readonly property bool choosingNew: !!ask && ask.new === true
    readonly property var requester: request ? request.requester ?? null : null
    readonly property bool blankNew: choosingNew && entry.text === ""
    readonly property bool confirmingBlank: keyring && confirming && request.blank_confirm === true
    readonly property bool cancelLeads: confirmingBlank || (!!gnupg && confirming && !messaging)
    readonly property bool refusable: !!request && request.refusable === true
    readonly property bool mismatched: choosingNew && again.text !== "" && again.text !== entry.text
    readonly property bool takesLetters: !held && (touching || (passwordChosen && !asking))
    property string shookFor: ""
    property int shookAt: 0
    property string missesFor: ""
    property int missesAt: 0
    property var shownFor: null
    property string shownSource: ""
    property string lastSource: ""
    property real lastLeftAt: 0
    property bool held: false
    property bool detailsOpen: false
    property bool chosen: false
    property bool passwordChosen: false
    property string typedAhead: ""
    property string touchRefusal: ""

    function placeholder(): string {
        const asked = request ? request.ask : null
        if (!asked)
            return ""
        if (gnupg)
            return gnupg.placeholder ?? ""
        if (keyring) {
            if (asked.new)
                return "New password"
            return request.keyring === "login" ? "Login password" : "Passphrase"
        }
        const said = asked.text.trim().replace(/:+$/, "").trim()
        if (said !== "" && said.toLowerCase() !== "password")
            return said
        return request.as_other ? `Password for ${request.as_other}` : "Your password"
    }

    function mainText(): string {
        if (touching)
            return "Use Password"
        return request?.continue ?? (gnupg ? gnupg.button : keyring ? "Unlock" : "Authenticate")
    }

    function ready(): bool {
        if (!asking || request.id === "")
            return false
        if (confirming)
            return true
        if (choosingNew)
            return again.text === entry.text
        return entry.text !== ""
    }

    function submit(): void {
        if (!ready())
            return
        const answer = { id: request.id }
        if (!confirming)
            answer.text = entry.text
        if (request.choice)
            answer.chosen = chosen
        Core.call("prompt.answer", answer, Core.logged("polkit: answer"))
        if (gnupg)
            forgetTyped()
    }

    function usePassword(): void {
        if (!touching || passwordChosen)
            return
        passwordChosen = true
        touchRefusal = ""
        if (!asked) {
            preview.kind = ""
            return
        }
        Core.call("prompt.password", { id: asked.id }, (ok, reply) => {
            if (ok)
                return
            polkit.passwordChosen = false
            polkit.typedAhead = ""
            polkit.touchRefusal = reply?.msg ?? ""
        })
    }

    function dismiss(): void { turnDown({}) }

    function turnDown(how: var): void {
        if (asked)
            Core.call("prompt.cancel", Object.assign({ id: asked.id }, how), Core.logged("polkit: cancel"))
        else
            close()
    }

    function send(args: var): void {
        if (args[0] === "preview" && !asked) {
            preview.kind = args[1] ?? ""
            previewing = true
            open([])
        }
    }

    function shakeOnFailure(): void {
        if (!asked)
            return
        if (asked.id !== shookFor) {
            shookFor = asked.id
            shookAt = asked.failed
            return
        }
        if (asked.failed > shookAt) {
            shookAt = asked.failed
            shake.play()
        }
    }

    function refuseOnMiss(): void {
        const touch = asked ? asked.touch ?? null : null
        if (!touch) {
            missesFor = ""
            return
        }
        if (asked.id !== missesFor) {
            missesFor = asked.id
            missesAt = touch.misses
            return
        }
        if (touch.misses > missesAt) {
            missesAt = touch.misses
            touchRefusal = ""
            entry.refuse()
        }
    }

    function freshRequest(): void {
        const id = request ? request.id : ""
        if (id === shownFor)
            return
        holdAfterAnother(id)
        shownFor = id
        detailsOpen = false
        passwordChosen = false
        typedAhead = ""
        touchRefusal = ""
        forgetTyped()
        Qt.callLater(buttons.focusForRequest)
        chosen = request && request.choice ? request.choice.chosen : false
    }

    function holdAfterAnother(id: string): void {
        if (shownFor) {
            lastSource = shownSource
            lastLeftAt = Date.now()
        }
        shownSource = id === "" ? "" : request.source ?? "polkit"
        const followsAnother = lastSource !== "" && Date.now() - lastLeftAt < Tokens.authFollowsWithin
        held = id !== "" && followsAnother && [shownSource, lastSource].includes("gnupg")
        if (held)
            quiet.restart()
        else
            quiet.stop()
    }

    function forgetTyped(): void {
        entry.forget()
        again.setText("")
        again.revealed = false
    }

    function takeAsk(): void {
        freshRequest()
        again.setText("")
        entry.take(typedAhead)
        typedAhead = ""
        passwordChosen = false
    }

    function key(event: var): void {
        if (held && event.key !== Qt.Key_Escape) {
            quiet.restart()
            event.accepted = true
            return
        }
        const letter = takesLetters ? ListKeys.typedLetter(event) : ""
        if (event.key === Qt.Key_Escape) {
            dismiss()
            event.accepted = true
        } else if (confirming && !cancelLeads && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
            submit()
            event.accepted = true
        } else if (event.key === Qt.Key_Backspace && typedAhead !== "") {
            typedAhead = Array.from(typedAhead).slice(0, -1).join("")
            event.accepted = true
        } else if (letter !== "") {
            typedAhead += letter
            usePassword()
            event.accepted = true
        }
    }

    AuthPreview { id: preview }
    Timer {
        id: quiet
        interval: Tokens.authQuietFor
        onTriggered: polkit.held = false
    }
    GnupgWords { id: gnupgWords }
    Topic {
        id: prompts
        name: "prompts"
        onListChanged: {
            polkit.shakeOnFailure()
            polkit.refuseOnMiss()
        }
    }

    onRequestChanged: freshRequest()
    onAskedChanged: {
        if (asked)
            previewing = false
        else if (prompts.ready && !previewing)
            close()
    }
    onRefusableChanged: Qt.callLater(buttons.focusForRequest)
    onCancelLeadsChanged: Qt.callLater(buttons.focusForRequest)
    onAskKeyChanged: if (askKey !== "") takeAsk()
    onTouchingChanged: touchRefusal = ""
    onGone: {
        forgetTyped()
        previewing = false
        preview.kind = ""
        passwordChosen = false
        typedAhead = ""
    }
    onKeyPressed: event => key(event)

    Shake { id: shake; around: sheet.face; corner: sheet.radius }

    Glass {
        id: sheet
        transform: Translate { x: shake.offset }

        Column {
            id: column
            width: Tokens.authWidth
            topPadding: Tokens.authPadTop
            leftPadding: Tokens.authPadSide
            rightPadding: Tokens.authPadSide
            bottomPadding: Tokens.authPadBottom

            readonly property real inner: width - leftPadding - rightPadding

            AuthHeader {
                width: column.inner
                request: polkit.request
                requester: polkit.requester
                keyring: polkit.keyring
                fixedHeadline: polkit.gnupg?.headline ?? ""
            }
            AuthDetails {
                width: column.inner
                request: polkit.request
                requester: polkit.requester
                keyring: polkit.keyring
                opened: polkit.detailsOpen
                onToggled: polkit.detailsOpen = !polkit.detailsOpen
            }
            Item { width: 1; height: Tokens.authFieldAbove; visible: !polkit.confirming }
            AuthEntry {
                id: entry
                visible: !polkit.confirming
                width: column.inner
                touching: polkit.touching
                asking: polkit.asking
                echo: !!polkit.ask && polkit.ask.echo === true
                placeholder: polkit.placeholder()
                onAccepted: polkit.choosingNew ? again.focusField() : polkit.submit()
                onKeyPressed: event => polkit.key(event)
            }
            Item { width: 1; height: Tokens.authLineGap; visible: polkit.choosingNew }
            Field {
                id: again
                objectName: "polkit.again"
                visible: polkit.choosingNew
                width: column.inner
                password: true
                placeholder: polkit.gnupg?.again ?? "Confirm password"
                enabled: polkit.asking
                error: polkit.mismatched
                onAccepted: {
                    if (!polkit.blankNew)
                        polkit.submit()
                }
                onKeyPressed: event => polkit.key(event)
            }
            Item { width: 1; height: Tokens.authChoiceAbove; visible: choice.visible }
            CheckLine {
                id: choice
                visible: !!polkit.request && !!polkit.request.choice
                width: column.inner
                text: polkit.request && polkit.request.choice ? polkit.request.choice.label : ""
                chosen: polkit.chosen
                onToggled: polkit.chosen = !polkit.chosen
            }
            Item { width: 1; height: Tokens.authStatusAbove }
            AuthStatus {
                width: column.inner
                request: polkit.request
                touching: polkit.touching
                mismatched: polkit.mismatched
                mismatch: polkit.gnupg?.mismatch ?? "The passwords don't match"
                refusal: polkit.touchRefusal
            }
            Item { width: 1; height: Tokens.authButtonsAbove }
            AuthButtons {
                id: buttons
                width: column.inner
                cancelText: polkit.request?.cancel ?? "Cancel"
                cancelShown: !polkit.messaging
                cancelLeads: polkit.cancelLeads
                mainText: polkit.mainText()
                mainEnabled: polkit.touching ? !polkit.passwordChosen : polkit.ready()
                mainQuiet: polkit.touching || polkit.cancelLeads
                dangerous: polkit.confirmingBlank
                cancelTakesKeys: polkit.cancelLeads && !polkit.refusable
                onDismissed: polkit.turnDown(polkit.refusable ? { refused: true } : {})
                onChosen: polkit.touching ? polkit.usePassword() : polkit.submit()
            }
        }
    }
}
