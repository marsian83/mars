pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property string value: flow.samePass ? flow.password : flow.passphrase
    readonly property string repeat: flow.samePass ? flow.password : flow.passphraseRepeat
    property real askedId: -1
    readonly property var strength: Engine.strength.id === askedId && checkedValue === value ? Engine.strength : ({})
    property string checkedValue: ""
    readonly property bool measured: strength.score !== undefined
    readonly property bool onlySame: flow.samePass && measured && strength.score > 2
    readonly property bool weak: measured && strength.weak === true && !onlySame
    readonly property int untypable: measured ? (strength.untypable ?? []).length : 0
    readonly property bool mismatch: !flow.samePass && flow.passphraseRepeat !== "" && flow.passphrase !== flow.passphraseRepeat
                                     && flow.passphraseRepeat.length >= flow.passphrase.length
    property bool warned: false
    property string problem: ""

    function measure(): void {
        warned = false
        problem = ""
        if (value === "") {
            askedId = -1
            checkedValue = ""
            return
        }
        checkedValue = value
        askedId = Engine.send("check_passphrase", { value: value }, null)
    }

    title: InstallerWords.passphrase.title
    line: InstallerWords.passphrase.line(flow.keyboard?.startsAsUs ? InstallerWords.keyboard.us : flow.keyboard?.name ?? "")
    nextText: warned ? InstallerWords.passphrase.anyway : InstallerWords.next
    nextTone: warned ? "danger" : ""
    nextEnabled: value !== "" && value === repeat && measured
    nextWhy: flow.samePass ? InstallerWords.passphrase.typeLogin : InstallerWords.passphrase.typeTwice
    first: flow.samePass ? sameLine : passphraseField
    onValueChanged: wait.restart()
    Component.onCompleted: measure()
    onProceeded: {
        if ((weak || untypable > 0) && !warned) {
            warned = true
            return
        }
        busy = true
        problem = ""
        flow.answer("disk_passphrase", { value: value, repeat: repeat, accept_weak: strength.weak === true,
                                         accept_untypable: untypable > 0 }, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.forward()
        })
    }

    Timer {
        id: wait
        interval: Tokens.installerStrengthDebounceMs
        onTriggered: page.measure()
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallSwitchLine {
            id: sameLine
            width: parent.width
            title: InstallerWords.passphrase.same
            sub: InstallerWords.passphrase.sameSub
            checked: page.flow.samePass
            onToggled: on => {
                page.flow.samePass = on
                if (!on)
                    Qt.callLater(passphraseField.forceActiveFocus)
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
                password: true
                text: page.flow.passphrase
                onEdited: text => page.flow.passphrase = text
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
            shown: page.measured
            score: page.strength.score ?? 0
            words: InstallerWords.passphrase.strength[page.strength.score ?? 0] ?? ""
        }
        Txt {
            width: parent.width
            visible: text !== ""
            role: "caption"
            wrapMode: Text.Wrap
            text: page.onlySame ? "" : InstallerWords.feedbackLine(page.strength.feedback)
        }
        Txt {
            width: parent.width
            visible: page.warned || page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem !== "" ? page.problem
                : page.untypable > 0 ? InstallerWords.passphrase.untypable(page.untypable)
                : InstallerWords.passphrase.weak
        }
    }
}
