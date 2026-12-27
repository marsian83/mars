pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    property bool whole: false
    readonly property bool finished: report.sent !== "" || report.saved !== null

    function begin(): void {
        whole = false
        saidField.clear()
        report.begin()
        open()
    }
    function leaveField(event: var): void {
        if (event.key !== Qt.Key_Tab && event.key !== Qt.Key_Backtab)
            return
        event.accepted = true
        saidField.input.nextItemInFocusChain(event.key === Qt.Key_Tab).forceActiveFocus(Qt.TabFocusReason)
    }

    objectName: "about.reportDialog"
    title: report.sent !== "" ? "Finish on GitHub" : report.saved ? "Report saved" : "Report a Problem"
    cardWidth: Tokens.storeScriptWidth
    firstFocus: saidField
    scrimDismisses: finished || report.said === ""

    ReportState {
        id: report
        said: saidField.text
    }

    component Choice: CheckTile {
        id: choice
        property string title
        property string sub
        Accessible.name: `${title}, ${sub}`
        width: parent.width
        Column {
            width: parent.width
            Txt { width: parent.width; elide: Text.ElideRight; text: choice.title }
            Txt { width: parent.width; elide: Text.ElideRight; role: "sub"; text: choice.sub }
        }
    }

    ScrollBox {
        id: form
        width: parent.width
        maxHeight: dialog.bodyMost
        followsFocus: dialog.isOpen
        spacing: Tokens.fieldGap
        visible: !dialog.finished

        Txt { width: parent.width; role: "sub"; text: "What happened?" }
        MultilineField {
            id: saidField
            objectName: "about.said"
            width: parent.width
            placeholder: "What you did, and what went wrong"
            input.Accessible.name: "What happened?"
            input.activeFocusOnTab: true
            onKeyPressed: event => dialog.leaveField(event)
        }
        Txt { width: parent.width; role: "sub"; text: "Send with it" }
        Column {
            width: parent.width
            spacing: Tokens.controlGap
            Choice {
                objectName: "about.withComputer"
                title: "About this computer"
                sub: "Model, parts and versions"
                enabled: report.hasComputer
                chosen: report.withComputer && (report.hasComputer || report.reading)
                onToggled: report.withComputer = !report.withComputer
            }
            Choice {
                objectName: "about.withErrors"
                title: "Recent errors"
                sub: report.errorsWords
                enabled: report.hasErrors
                chosen: report.withErrors && (report.hasErrors || report.reading)
                onToggled: report.withErrors = !report.withErrors
            }
        }
        DisclosureLine {
            objectName: "about.whole"
            width: parent.width
            text: dialog.whole ? "Hide the Report" : "See the Whole Report"
            open: dialog.whole
            onToggled: dialog.whole = !dialog.whole
        }
        Grow {
            width: parent.width
            open: dialog.whole
            InsetCard {
                width: parent.width
                ScrollBox {
                    id: box
                    width: parent.width
                    maxHeight: Tokens.storeSheetScroll
                    ReadText {
                        width: box.width - box.indicatorRoom
                        mono: true
                        size: Tokens.secondary
                        shown: report.reading ? "Collecting the details…" : report.text
                    }
                }
            }
        }
        RowNote {
            width: parent.width
            tone: report.failure !== "" ? "danger" : ""
            text: report.failure !== "" ? report.failure
                : "Your name, network names and addresses are taken out. GitHub reports are public, and you send it yourself there."
        }
    }
    Column {
        width: parent.width
        spacing: Tokens.fieldGap
        visible: dialog.finished
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            text: report.saved ? `It’s in ${report.saved.folder} as ${report.saved.name}. Send it to whoever is helping you.`
                : "Your report is open in the browser. Read it once more, then press Create there."
        }
        RowNote {
            width: parent.width
            visible: report.sent === "copied"
            text: "All of it is also copied, in case the page opens empty or shows only a part: click in the text box and paste."
        }
    }

    buttons: [
        Button {
            visible: !dialog.finished
            filled: true
            text: "Cancel"
            onClicked: dialog.dismiss()
        },
        Button {
            objectName: "about.saveReport"
            visible: !dialog.finished
            filled: true
            enabled: report.canSend
            text: "Save as File"
            onClicked: report.saveAsFile()
        },
        Button {
            objectName: "about.github"
            visible: !dialog.finished
            kind: "primary"
            enabled: report.canSend
            text: "Continue on GitHub"
            onClicked: report.openOnGitHub()
        },
        Button {
            visible: report.saved !== null
            filled: true
            text: "Show in Files"
            onClicked: report.showSaved()
        },
        Button {
            id: doneButton
            objectName: "about.reportDone"
            visible: dialog.finished
            kind: "primary"
            text: "Done"
            onClicked: dialog.dismiss()
        }
    ]
    onFinishedChanged: if (finished && isOpen) doneButton.forceActiveFocus()
}
