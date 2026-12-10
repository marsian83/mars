pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var strength: flow.strength
    readonly property bool measured: strength.score !== undefined
    readonly property bool weak: measured && strength.weak === true
    readonly property int untypable: measured ? (strength.untypable ?? []).length : 0
    readonly property bool kept: flow.passphrase === "" && !flow.samePass && flow.answers.settled(step) && !flow.state.passphrase_same_as_login
    readonly property bool mismatch: flow.passphraseRepeat !== "" && flow.passphrase !== flow.passphraseRepeat
                                     && flow.passphraseRepeat.length >= flow.passphrase.length
    readonly property bool typed: flow.passphrase !== "" && flow.passphrase === flow.passphraseRepeat && measured

    title: InstallerWords.passphrase.title
    line: InstallerWords.passphrase.line(flow.keyboard?.startsAsUs ? InstallerWords.keyboard.us : flow.keyboard?.name ?? "")
    nextText: flow.passphraseWarned ? InstallerWords.passphrase.anyway : InstallerWords.next
    nextTone: flow.passphraseWarned ? "danger" : ""
    nextEnabled: flow.samePass || typed || kept
    nextWhy: InstallerWords.passphrase.typeTwice
    first: sameLine
    onProceeded: {
        if (!flow.samePass && (weak || untypable > 0) && !flow.passphraseWarned) {
            flow.passphraseWarned = true
            return
        }
        flow.next()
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
                    page.flow.setProblem(page.step, "")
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
                    page.flow.passphraseWarned = false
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
            visible: !page.flow.samePass
            shown: page.measured
            score: page.strength.score ?? 0
            words: InstallerWords.passphrase.strength[page.strength.score ?? 0] ?? ""
        }
        Txt {
            width: parent.width
            visible: text !== "" && !page.flow.samePass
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
                : !page.flow.passphraseWarned || page.flow.samePass ? ""
                : page.untypable > 0 ? InstallerWords.passphrase.untypable(page.untypable)
                : InstallerWords.passphrase.weak
        }
    }
}
