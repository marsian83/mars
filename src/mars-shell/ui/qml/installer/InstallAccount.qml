pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool mismatch: flow.passwordRepeat !== "" && flow.password !== flow.passwordRepeat && repeatTouched
    readonly property bool kept: flow.password === "" && flow.answers.userKept()
    readonly property bool held: (flow.values.user ?? null) !== null
    property bool repeatTouched: false

    title: InstallerWords.account.title
    line: InstallerWords.account.line
    nextEnabled: flow.fullName.trim() !== "" && flow.userName !== "" && flow.hostName !== ""
                 && ((flow.password !== "" && flow.password === flow.passwordRepeat) || kept)
    nextWhy: held && !kept ? InstallerWords.account.passwordAgain : InstallerWords.account.fillFirst
    first: fullName
    onProceeded: flow.next()

    Timer {
        id: naming
        interval: Tokens.installerNamesDebounceMs
        onTriggered: page.flow.nameAccount()
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallField {
            id: fullName
            width: parent.width
            label: InstallerWords.account.fullName
            placeholder: InstallerWords.account.fullNameHint
            text: page.flow.fullName
            onEdited: text => {
                page.flow.fullName = text
                if (!page.flow.userNameEdited)
                    naming.restart()
            }
        }
        InstallField {
            width: parent.width
            label: InstallerWords.account.userName
            placeholder: InstallerWords.account.userNameHint
            mono: true
            text: page.flow.userName
            note: InstallerWords.account.home(page.flow.userName)
            onEdited: text => {
                page.flow.userName = text
                page.flow.userNameEdited = text !== ""
                naming.restart()
            }
        }
        Row {
            width: parent.width
            spacing: Tokens.gap
            InstallField {
                width: (parent.width - Tokens.gap) / 2
                label: InstallerWords.account.password
                placeholder: page.kept ? InstallerWords.account.unchanged : ""
                password: true
                text: page.flow.password
                onEdited: text => page.flow.password = text
            }
            InstallField {
                width: (parent.width - Tokens.gap) / 2
                label: InstallerWords.account.repeat
                password: true
                text: page.flow.passwordRepeat
                bad: page.mismatch
                note: page.mismatch ? InstallerWords.account.mismatch : ""
                onEdited: text => {
                    page.flow.passwordRepeat = text
                    page.repeatTouched = text.length >= page.flow.password.length
                }
            }
        }
        Txt {
            width: parent.width
            visible: page.flow.hostName !== "" && page.problem === ""
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.account.host(page.flow.hostName)
        }
        Txt {
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
