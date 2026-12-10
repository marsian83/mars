pragma ComponentBehavior: Bound
import QtQuick

Sheet {
    id: tripwire
    name: "tripwire"
    systemModal: true
    property bool previewing: false
    readonly property var preview: [
        {
            id: "",
            group: "docker",
            title: "Your account was added to “docker”",
            meaning: "Runs containers, which is full control of this computer without a password",
            grave: true,
            at: Date.now(),
            phase: "failed",
            note: null,
            error: "The system didn't answer. Try again."
        },
        {
            id: "",
            group: "video",
            title: "Your account was added to “video”",
            meaning: "Uses cameras and the screen directly",
            grave: true,
            at: Date.now(),
            phase: "removed",
            note: "Removed. Anything already started with it keeps it until you log out.",
            error: null
        }
    ]
    readonly property var asked: prompts.list.filter(p => p.kind === "group.added")
    readonly property var changes: asked.length > 0 ? asked : previewing ? preview : []
    readonly property bool allAnswered: changes.length > 0
        && changes.every(change => change.phase === "confirmed" || change.phase === "removed")
    property bool answerFailed: false
    readonly property bool mayWait: !allAnswered
        && (answerFailed || changes.some(change => change.phase === "failed"))

    function choose(change: var, choice: string): void {
        if (change.id === "")
            return
        const log = Core.logged("tripwire: answer")
        Core.call("prompt.answer", { id: change.id, choice: choice }, (ok, reply) => {
            tripwire.answerFailed = !ok
            log(ok, reply)
        })
    }

    function putAway(rows: var): void {
        if (rows.length === 0) {
            close()
            return
        }
        const log = Core.logged("tripwire: put away")
        for (const change of rows)
            Core.call("prompt.cancel", { id: change.id }, (ok, reply) => {
                log(ok, reply)
                if (!ok)
                    tripwire.close()
            })
    }

    function send(args: var): void {
        if (args[0] === "preview" && asked.length === 0) {
            previewing = true
            open([])
        }
    }

    Topic {
        id: prompts
        name: "prompts"
    }

    onAskedChanged: {
        if (asked.length > 0)
            previewing = false
        else if (prompts.ready && !previewing)
            close()
    }
    onGone: {
        previewing = false
        answerFailed = false
    }
    onKeyPressed: event => {
        if (event.key === Qt.Key_Escape || event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
            event.accepted = true
    }

    Glass {
        Column {
            id: column
            width: Tokens.authWidth
            topPadding: Tokens.authPadTop
            leftPadding: Tokens.authPadSide
            rightPadding: Tokens.authPadSide
            bottomPadding: Tokens.authPadBottom

            readonly property real inner: width - leftPadding - rightPadding

            Item {
                width: column.inner
                height: Tokens.badgeLarge + Tokens.authBadgeBelow
                AppBadge {
                    anchors.horizontalCenter: parent.horizontalCenter
                    glyph: Tokens.glyphAdmin
                }
            }
            Txt {
                width: column.inner
                role: "headline"
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                text: tripwire.changes.length > 1 ? "Were these you?" : "Was this you?"
            }
            Item { width: 1; height: Tokens.authLineGap }
            Txt {
                width: column.inner
                role: "meta"
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                text: "Your account was given access it didn't have. If you didn't do this, undo it."
            }
            Repeater {
                model: tripwire.changes
                delegate: GroupChange {
                    required property var modelData
                    width: column.inner
                    change: modelData
                    onChosen: choice => tripwire.choose(modelData, choice)
                }
            }
            Item { width: 1; height: Tokens.authButtonsAbove; visible: tripwire.allAnswered || tripwire.mayWait }
            Button {
                objectName: "tripwire.done"
                visible: tripwire.allAnswered
                width: column.inner
                height: Math.max(Tokens.authButtonHeight, implicitHeight)
                kind: "primary"
                text: "Done"
                onClicked: tripwire.putAway(tripwire.asked)
            }
            Button {
                objectName: "tripwire.later"
                visible: tripwire.mayWait
                width: column.inner
                height: Math.max(Tokens.authButtonHeight, implicitHeight)
                filled: true
                text: "Later"
                onClicked: tripwire.putAway(tripwire.asked.filter(change => change.phase === "failed"))
            }
        }
    }
}
