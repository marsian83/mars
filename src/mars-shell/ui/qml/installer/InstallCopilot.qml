pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property bool got: flow.copilot.key !== null
    readonly property var modes: [{ id: "dictation", name: InstallerWords.copilot.dictation }, { id: "right_ctrl", name: InstallerWords.copilot.rightCtrl }]

    title: InstallerWords.copilot.title
    line: InstallerWords.copilot.line
    nextText: got ? InstallerWords.next : InstallerWords.skip
    nextPrimary: got
    first: got ? modeList : keyTile
    onProceeded: flow.next()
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
            swap: GlyphSwap { among: [Tokens.glyphCheck, Tokens.glyphKeyboard] }
            text: InstallerWords.copilot.key
            chosen: page.got
            Accessible.name: InstallerWords.copilot.keyName(page.got)
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: page.got ? "body" : "sub"
            wrapMode: Text.Wrap
            text: page.got ? InstallerWords.copilot.got(page.flow.copilot.mode) : InstallerWords.copilot.waiting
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
            chosen: page.flow.copilot.mode
            name: InstallerWords.copilot.modes
            onChose: entry => page.flow.copilot.mode = entry.id
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.got
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.copilot.later(page.flow.copilot.mode, Host.dictationFits)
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
