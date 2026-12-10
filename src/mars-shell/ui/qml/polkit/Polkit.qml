pragma ComponentBehavior: Bound
import QtQuick

Sheet {
    id: polkit
    name: "polkit"
    systemModal: true
    property bool previewTouching: false
    readonly property var preview: ({
        id: "",
        message: "Authentication is needed to run `/usr/bin/true' as the super user",
        program: "/usr/bin/true",
        action: "org.freedesktop.policykit.exec",
        requester: { app: "Ghostty", icon: "com.mitchellh.ghostty", process: "pkexec", pid: 4242, command: "pkexec /usr/bin/true" },
        phase: previewTouching ? "touching" : "asking",
        ask: previewTouching ? null : { text: "Password:", echo: false },
        touch: previewTouching ? { misses: 0 } : null,
        failed: 0
    })
    property bool previewing: false
    readonly property var asked: prompts.list.find(p => p.kind === "auth") ?? null
    readonly property var request: asked ?? (previewing ? preview : null)
    readonly property bool keyring: !!request && request.source === "keyring"
    readonly property bool confirming: !!request && request.confirm === true
    readonly property bool asking: !!request && request.phase === "asking"
    readonly property bool touching: !!request && request.phase === "touching"
    readonly property var ask: asking && !confirming ? request.ask : null
    readonly property bool choosingNew: !!ask && ask.new === true
    readonly property var requester: request ? request.requester ?? null : null
    readonly property bool blankNew: choosingNew && entry.text === ""
    readonly property bool confirmingBlank: keyring && confirming && request.blank_confirm === true
    readonly property bool mismatched: choosingNew && again.text !== "" && again.text !== entry.text
    readonly property bool takesLetters: touching || (passwordChosen && !asking)
    property string shookFor: ""
    property int shookAt: 0
    property string missesFor: ""
    property int missesAt: 0
    property var shownFor: null
    property bool detailsOpen: false
    property bool chosen: false
    property bool passwordChosen: false
    property string typedAhead: ""
    property string touchRefusal: ""

    function placeholder(): string {
        const asked = request ? request.ask : null
        if (!asked)
            return ""
        if (request.source === "keyring") {
            if (asked.new)
                return "New password"
            return request.keyring === "login" ? "Login password" : "Passphrase"
        }
        const said = asked.text.trim().replace(/:+$/, "").trim()
        if (said !== "" && said.toLowerCase() !== "password")
            return said
        return request.as_other ? `Password for ${request.as_other}` : "Your password"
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
    }

    function usePassword(): void {
        if (!touching || passwordChosen)
            return
        passwordChosen = true
        touchRefusal = ""
        if (!asked) {
            previewTouching = false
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

    function dismiss(): void {
        if (asked)
            Core.call("prompt.cancel", { id: asked.id }, Core.logged("polkit: cancel"))
        else
            close()
    }

    function send(args: var): void {
        if (args[0] === "preview" && !asked) {
            previewTouching = args[1] === "touch"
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
        shownFor = id
        detailsOpen = false
        passwordChosen = false
        typedAhead = ""
        touchRefusal = ""
        chosen = request && request.choice ? request.choice.chosen : false
    }

    function takeAsk(): void {
        again.clear()
        entry.take(typedAhead)
        typedAhead = ""
        passwordChosen = false
    }

    function key(event: var): void {
        const letter = takesLetters ? ListKeys.typedLetter(event) : ""
        if (event.key === Qt.Key_Escape) {
            dismiss()
            event.accepted = true
        } else if (confirming && !confirmingBlank && (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)) {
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
    onConfirmingBlankChanged: {
        if (confirmingBlank)
            cancel.forceActiveFocus()
    }
    onAskChanged: if (ask) takeAsk()
    onTouchingChanged: touchRefusal = ""
    onGone: {
        entry.clear()
        again.clear()
        previewing = false
        previewTouching = false
        passwordChosen = false
        typedAhead = ""
    }
    onKeyPressed: event => key(event)

    Shake { id: shake }

    Glass {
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
                placeholder: "Confirm password"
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
                refusal: polkit.touchRefusal
            }
            Item { width: 1; height: Tokens.authButtonsAbove }
            Row {
                id: buttons
                spacing: Tokens.authButtonGap
                readonly property real half: (column.inner - spacing) / 2
                Button {
                    id: cancel
                    objectName: "polkit.cancel"
                    width: buttons.half
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    kind: polkit.confirmingBlank ? "primary" : "plain"
                    filled: !polkit.confirmingBlank
                    text: polkit.request ? polkit.request.cancel ?? "Cancel" : "Cancel"
                    onClicked: polkit.dismiss()
                }
                Button {
                    objectName: "polkit.authenticate"
                    width: buttons.half
                    height: Math.max(Tokens.authButtonHeight, implicitHeight)
                    kind: polkit.touching || polkit.confirmingBlank ? "plain" : "primary"
                    filled: polkit.touching || polkit.confirmingBlank
                    tone: polkit.confirmingBlank ? "danger" : ""
                    text: polkit.touching ? "Use Password"
                        : polkit.request ? polkit.request.continue ?? (polkit.keyring ? "Unlock" : "Authenticate") : "Authenticate"
                    enabled: polkit.touching ? !polkit.passwordChosen : polkit.ready()
                    onClicked: polkit.touching ? polkit.usePassword() : polkit.submit()
                }
            }
        }
    }
}
