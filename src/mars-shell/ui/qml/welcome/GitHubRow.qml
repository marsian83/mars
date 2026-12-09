pragma ComponentBehavior: Bound
import QtQuick

OptionalRow {
    id: githubRow

    required property Welcome welcome
    required property bool watching
    readonly property var told: welcome.row("github")
    readonly property string rowState: told?.state ?? ""
    readonly property var account: accountTopic.data
    readonly property bool signingIn: account.signing_in !== undefined
    readonly property string code: account.signing_in?.code ?? ""
    readonly property bool finishing: account.signing_in?.finishing === true
    readonly property bool copied: account.signing_in?.copied === true
    readonly property string failed: account.failed ?? ""
    readonly property string idleWords: "Sign in once and git push just works."
    property string trouble: ""

    readonly property Topic accountTopic: Topic {
        name: githubRow.told !== null && (githubRow.watching && !githubRow.hidden || githubRow.welcome.isOpen && githubRow.signingIn) ? "github.account" : ""
    }

    function signIn(): void {
        trouble = ""
        Core.call("github.sign_in", {}, (ok, reply) => {
            if (!ok)
                githubRow.trouble = Format.failure(reply)
        })
    }
    function stop(): void {
        Core.call("github.sign_in_stop", {}, Core.logged("welcome: stop signing in to GitHub"))
    }
    function words(): string {
        if (done)
            return told?.detail ?? "Signed in."
        if (code !== "")
            return copied ? "Code copied. Enter it on github.com." : "Enter this code on github.com."
        if (signingIn)
            return idleWords
        if (trouble !== "")
            return trouble
        return failed !== "" ? failed : idleWords
    }

    visible: told !== null && !folded
    lead: Tokens.glyphGitHub
    title: "GitHub"
    done: rowState === "done"
    hidden: rowState === "hidden"
    hiddenWords: "GitHub hidden. Sign in any time with gh auth login."
    sub: words()
    subTone: !signingIn && (trouble !== "" || failed !== "") ? "danger" : ""
    subLead: code !== "" ? codeShown : null
    action: signingIn ? stopping : signing
    onHideAsked: {
        if (signingIn)
            stop()
        welcome.hideRow("github")
    }
    onUndone: welcome.unhideRow("github")

    readonly property Component codeShown: Component {
        Txt {
            role: "sub"
            mono: true
            color: Theme.fg
            rightPadding: Tokens.subLeadGap
            text: githubRow.code
        }
    }
    readonly property Component signing: Component {
        Button {
            text: githubRow.failed !== "" || githubRow.trouble !== "" ? "Try again" : "Sign in"
            onClicked: githubRow.signIn()
        }
    }
    readonly property Component stopping: Component {
        Row {
            spacing: Tokens.controlGap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: githubRow.code === ""
                spinning: visible
            }
            CopyButton {
                anchors.verticalCenter: parent.verticalCenter
                visible: githubRow.code !== ""
                text: githubRow.code
            }
            Button {
                anchors.verticalCenter: parent.verticalCenter
                visible: !githubRow.finishing
                text: "Cancel"
                onClicked: githubRow.stop()
            }
        }
    }
}
