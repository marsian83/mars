pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property string key: Engine.recoveryKey
    readonly property var groups: key.split("-").filter(group => group !== "")
    readonly property var lines: [groups.slice(0, Math.ceil(groups.length / 2)).join("-"), groups.slice(Math.ceil(groups.length / 2)).join("-")]
        .filter(text => text !== "")
    readonly property var code: key !== "" ? QrMatrix.rowsOf(key) : []
    property string problem: ""

    title: InstallerWords.recovery.title
    line: InstallerWords.recovery.line
    nextEnabled: flow.recoverySaved && key !== ""
    nextWhy: key === "" ? InstallerWords.recovery.waiting : InstallerWords.recovery.tickFirst
    first: savedLine
    onProceeded: {
        if (flow.recoveryAcked) {
            flow.forward()
            return
        }
        busy = true
        problem = ""
        Engine.send("recovery_key_saved", {}, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.recoveryAcked = true
            page.flow.forward()
        })
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        Group {
            width: parent.width

            Item {
                width: parent.width
                implicitHeight: Tokens.installerQrSize + 2 * Tokens.cardPad

                Row {
                    visible: page.key === ""
                    x: Tokens.cardPad
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Tokens.gap
                    Spinner {
                        anchors.verticalCenter: parent.verticalCenter
                        spinning: parent.visible
                    }
                    Txt {
                        role: "sub"
                        text: InstallerWords.recovery.waiting
                    }
                }
                Column {
                    visible: page.key !== ""
                    x: Tokens.cardPad
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Tokens.controlGap
                    Accessible.role: Accessible.StaticText
                    Accessible.name: page.key
                    Repeater {
                        model: page.lines
                        Txt {
                            required property string modelData
                            role: "headline"
                            mono: true
                            text: modelData
                        }
                    }
                }
                QrTile {
                    visible: page.key !== ""
                    x: parent.width - Tokens.cardPad - width
                    anchors.verticalCenter: parent.verticalCenter
                    box: Tokens.installerQrSize
                    paper: true
                    rows: page.code
                    Accessible.role: Accessible.Graphic
                    Accessible.name: InstallerWords.recovery.code
                }
            }
        }
        CheckLine {
            id: savedLine
            text: InstallerWords.recovery.saved
            chosen: page.flow.recoverySaved
            onToggled: page.flow.recoverySaved = !page.flow.recoverySaved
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
