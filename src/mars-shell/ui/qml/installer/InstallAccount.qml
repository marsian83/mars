pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool userOk: /^[a-z_][a-z0-9_-]{0,31}$/.test(flow.userName)
    readonly property bool mismatch: flow.passwordRepeat !== "" && flow.password !== flow.passwordRepeat && repeatTouched
    property bool repeatTouched: false
    property string userProblem: ""
    property string problem: ""

    function nameFrom(fullName: string): string {
        return (fullName.trim().split(/\s+/)[0] ?? "").toLowerCase().normalize("NFD").replace(/[^a-z0-9_-]/g, "").replace(/^[^a-z_]+/, "")
    }

    title: InstallerWords.account.title
    line: InstallerWords.account.line
    nextEnabled: flow.fullName.trim() !== "" && userOk && flow.password !== "" && flow.password === flow.passwordRepeat
    nextWhy: InstallerWords.account.fillFirst
    first: fullName
    onProceeded: {
        busy = true
        problem = ""
        userProblem = ""
        flow.answer("user", { name: flow.userName, full_name: flow.fullName.trim(), password: flow.password }, (ok, reply) => {
            if (!ok) {
                page.busy = false
                page.userProblem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.answer("hostname", { name: page.flow.hostName }, (named, hostReply) => {
                page.busy = false
                if (!named) {
                    page.problem = InstallerCodeWords.replyWords(hostReply)
                    return
                }
                page.flow.forward()
            })
        })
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
                    page.flow.userName = page.nameFrom(text)
            }
        }
        InstallField {
            width: parent.width
            label: InstallerWords.account.userName
            placeholder: InstallerWords.account.userNameHint
            mono: true
            text: page.flow.userName
            bad: page.userProblem !== "" || (page.flow.userName !== "" && !page.userOk)
            note: page.userProblem !== "" ? page.userProblem
                : page.flow.userName !== "" && !page.userOk ? InstallerCodeWords.problems.bad_character
                : InstallerWords.account.home(page.flow.userName)
            onEdited: text => {
                page.flow.userName = text
                page.flow.userNameEdited = text !== ""
                page.userProblem = ""
            }
        }
        Row {
            width: parent.width
            spacing: Tokens.gap
            InstallField {
                width: (parent.width - Tokens.gap) / 2
                label: InstallerWords.account.password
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
            visible: page.flow.hostName !== ""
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
