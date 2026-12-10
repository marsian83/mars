pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool got: flow.copilotKey !== null
    readonly property var modes: [{ id: "dictation", name: InstallerWords.copilot.dictation }, { id: "right_ctrl", name: InstallerWords.copilot.rightCtrl }]
    property string problem: ""

    title: InstallerWords.copilot.title
    line: InstallerWords.copilot.line
    nextText: got ? InstallerWords.next : InstallerWords.skip
    nextPrimary: got
    first: got ? modeList : keyTile
    onProceeded: {
        busy = true
        problem = ""
        const key = got ? Object.assign({}, flow.copilotKey, { default: flow.copilotMode }) : null
        flow.answer("copilot_key", { key: key }, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.forward()
        })
    }
    onGotChanged: if (got) Qt.callLater(modeList.enter)

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        Tile {
            id: keyTile
            anchors.horizontalCenter: parent.horizontalCenter
            width: Tokens.installerKeyTile
            height: Tokens.installerKeyTile
            glyph: page.got ? Tokens.glyphCheck : Tokens.glyphKeyboard
            text: InstallerWords.copilot.key
            chosen: page.got
            Accessible.name: InstallerWords.copilot.keyName(page.got)
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: page.got ? "body" : "sub"
            wrapMode: Text.Wrap
            text: page.got ? InstallerWords.copilot.got(page.flow.copilotMode) : InstallerWords.copilot.waiting
        }
        Txt {
            width: parent.width
            visible: !page.got
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            text: InstallerWords.copilot.where
        }
        InstallOptionList {
            id: modeList
            visible: page.got
            entries: page.modes
            chosen: page.flow.copilotMode
            name: InstallerWords.copilot.modes
            onChose: entry => page.flow.copilotMode = entry.id
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.got
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.copilot.later(page.flow.copilotMode, Host.dictationFits)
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
