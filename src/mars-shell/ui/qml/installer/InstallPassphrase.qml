pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var strength: flow.strength
    readonly property bool measured: strength.score !== undefined
    readonly property bool weak: measured && strength.weak === true
    readonly property int untypable: measured && !flow.samePass ? (strength.untypable ?? []).length : 0
    readonly property bool warned: flow.warnedWeak || flow.warnedUntypable
    readonly property bool warningsShown: (!weak || flow.warnedWeak) && (untypable === 0 || flow.warnedUntypable)
    readonly property bool kept: flow.passphrase === "" && !flow.samePass && flow.answers.settled(step) && !flow.state.passphrase_same_as_login
    readonly property bool mismatch: flow.passphraseRepeat !== "" && flow.passphrase !== flow.passphraseRepeat
                                     && flow.passphraseRepeat.length >= flow.passphrase.length
    readonly property bool typed: flow.passphrase !== "" && flow.passphrase === flow.passphraseRepeat && measured
    readonly property var held: flow.state.answers?.disk_passphrase ?? null
    readonly property bool heldUntypable: flow.state.passphrase_same_as_login === true && held?.state === "invalid"
                                          && (held.problems ?? []).includes("untypable")
    readonly property bool loginUntypable: flow.samePass && ((measured && (strength.untypable ?? []).length > 0) || heldUntypable)

    title: InstallerWords.passphrase.title
    line: InstallerWords.passphrase.line(flow.keyboard?.startsAsUs ? InstallerWords.keyboard.us : flow.keyboard?.name ?? "")
    nextText: warned ? InstallerWords.passphrase.anyway : InstallerWords.next
    nextTone: warned ? "danger" : ""
    nextEnabled: (flow.samePass && measured && !loginUntypable) || typed || kept
    nextWhy: !flow.samePass ? InstallerWords.passphrase.typeTwice
           : loginUntypable ? InstallerWords.passphrase.loginUntypable : InstallerWords.passphrase.measuring
    first: sameLine
    onProceeded: {
        if (!warningsShown) {
            flow.warnedWeak = weak
            flow.warnedUntypable = untypable > 0
            return
        }
        flow.next()
    }
    Component.onCompleted: {
        if (!flow.samePass)
            return
        flow.strength = ({})
        flow.warnedWeak = false
        flow.measure()
    }

    Timer {
        id: wait
        interval: Tokens.installerStrengthDebounceMs
        onTriggered: page.flow.measure()
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        Group {
            width: parent.width
            SwitchRow {
                id: sameLine
                title: InstallerWords.passphrase.same
                sub: InstallerWords.passphrase.sameSub
                focusable: true
                key: "same"
                values: ({ same: page.flow.samePass })
                act: (change, done) => {
                    page.flow.samePass = change.same
                    page.flow.strength = ({})
                    page.flow.warnedWeak = false
                    page.flow.warnedUntypable = false
                    page.flow.setProblem(page.step, "")
                    if (change.same)
                        page.flow.measure()
                    done(true, null)
                }
            }
        }
        Row {
            width: parent.width
            visible: !page.flow.samePass
            spacing: Tokens.gap
            InstallField {
                id: passphraseField
                width: (parent.width - Tokens.gap) / 2
                label: InstallerWords.passphrase.value
                placeholder: page.kept ? InstallerWords.passphrase.unchanged : ""
                password: true
                text: page.flow.passphrase
                onEdited: text => {
                    page.flow.passphrase = text
                    page.flow.strength = ({})
                    page.flow.warnedWeak = false
                    page.flow.warnedUntypable = false
                    wait.restart()
                }
            }
            InstallField {
                width: (parent.width - Tokens.gap) / 2
                label: InstallerWords.passphrase.repeat
                password: true
                text: page.flow.passphraseRepeat
                bad: page.mismatch
                note: page.mismatch ? InstallerWords.passphrase.mismatch : ""
                onEdited: text => page.flow.passphraseRepeat = text
            }
        }
        StrengthMeter {
            width: parent.width
            visible: !page.flow.samePass || page.measured
            shown: page.measured
            score: page.strength.score ?? 0
            words: InstallerWords.passphrase.strength[page.strength.score ?? 0] ?? ""
        }
        Txt {
            width: parent.width
            visible: text !== ""
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.feedbackLine(page.strength.feedback)
        }
        Txt {
            width: parent.width
            visible: text !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem !== "" ? page.problem
                : page.loginUntypable ? InstallerWords.passphrase.loginUntypable
                : [page.flow.warnedWeak && page.weak ? InstallerWords.passphrase.weak : "",
                   page.flow.warnedUntypable && page.untypable > 0 ? InstallerWords.passphrase.untypable(page.untypable) : ""]
                  .filter(words => words !== "").join("\n")
        }
    }
}
