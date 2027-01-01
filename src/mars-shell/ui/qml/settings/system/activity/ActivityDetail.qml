pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: opened

    required property ActivityRow row
    readonly property ActivityView page: row.page
    readonly property var sample: row.sample
    readonly property var parts: sample.children ?? []
    readonly property list<string> actions: sample.actions ?? []
    readonly property var shares: page.sharesOf(sample)
    readonly property var actionWords: ({
        app: "Quit asks each window to close, or the app itself when it has none. Force quit stops the app and everything it started.",
        sound: "Restarts the sound server and its helpers. Playing audio pauses for a second.",
        portals: "Restarts file pickers and screen sharing. Open pickers close."
    })

    width: row.width
    topPadding: Tokens.pad
    bottomPadding: Tokens.pad
    spacing: Tokens.pad

    Grid {
        x: Tokens.textIndent
        width: opened.width - x - Tokens.pad
        columns: opened.shares.length
        columnSpacing: Tokens.cardPad
        Repeater {
            model: opened.shares.length
            ShareBar {
                required property int index
                width: (opened.width - Tokens.textIndent - Tokens.pad - (opened.shares.length - 1) * Tokens.cardPad) / opened.shares.length
                label: opened.shares[index]?.name ?? ""
                level: opened.shares[index]?.level ?? 0
            }
        }
    }
    Txt {
        x: Tokens.textIndent
        width: opened.width - x - Tokens.pad
        role: "caption"
        wrapMode: Text.Wrap
        text: "Share of what this computer is using right now."
    }
    Column {
        width: opened.width
        visible: opened.parts.length > 0
        Repeater {
            model: opened.parts.length
            ActivityChild {
                required property int index
                page: opened.page
                sample: opened.parts[index] ?? ({})
                parentOff: opened.row.off
            }
        }
    }
    Item {
        x: Tokens.textIndent
        width: opened.width - x - Tokens.pad
        height: Math.max(words.implicitHeight, acts.height)
        visible: opened.actions.length > 0
        Txt {
            id: words
            width: parent.width - acts.width - Tokens.gap
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            wrapMode: Text.Wrap
            text: opened.row.restarted ? "Restarted just now"
                : opened.actionWords[opened.sample.kind === "app" ? "app" : opened.sample.id] ?? ""
        }
        Row {
            id: acts
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Tokens.controlGap
            Button {
                visible: opened.actions.includes("quit") && !opened.row.quitting
                filled: true
                text: "Quit"
                onClicked: opened.page.run("activity.quit", { id: opened.sample.id }, null)
            }
            Button {
                id: forceButton
                visible: opened.actions.includes("force_quit") && !opened.row.quitting
                filled: true
                tone: "danger"
                text: "Force Quit…"
                onClicked: opened.page.askForceQuit(opened.sample, forceButton)
            }
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: opened.row.restartShown || opened.row.quitting
                spinning: visible
            }
            Button {
                visible: opened.actions.includes("restart") && !opened.row.restartShown
                filled: true
                text: "Restart"
                onClicked: opened.row.restart()
            }
        }
    }
}
