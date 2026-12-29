pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: statusTop
    required property StatusViewer viewer
    readonly property var person: viewer.person

    topPadding: Tokens.statusTopAbove
    bottomPadding: Tokens.chatTailGap
    spacing: Tokens.pad

    ProgressBars {
        x: Tokens.statusTopX
        width: statusTop.width - 2 * Tokens.statusTopX
        count: statusTop.viewer.posts.length
        current: statusTop.viewer.index
        progress: statusTop.viewer.progress
        ink: statusTop.viewer.ink
    }
    Item {
        x: Tokens.statusTopX
        width: statusTop.width - 2 * Tokens.statusTopX
        height: face.height
        Avatar {
            id: face
            size: Tokens.faceM
            ink: statusTop.viewer.ink
            name: statusTop.person.me ? "You" : (statusTop.person.name ?? "")
            picture: statusTop.person.me ? "" : (statusTop.person.picture ?? "")
        }
        Column {
            x: face.width + Tokens.pad
            anchors.verticalCenter: face.verticalCenter
            Txt { role: "title"; color: statusTop.viewer.ink; text: statusTop.person.me ? "My status" : (statusTop.person.name ?? "") }
            Txt { role: "sub"; color: statusTop.viewer.subInk; text: statusTop.viewer.post ? Format.since(statusTop.viewer.post.ts * 1000) : "" }
        }
        Row {
            anchors.right: parent.right
            anchors.verticalCenter: face.verticalCenter
            spacing: Tokens.controlGap
            Button {
                kind: "icon"
                glyph: statusTop.viewer.paused ? Tokens.glyphPlay : Tokens.glyphPause
                swap: GlyphSwap { among: [Tokens.glyphPlay, Tokens.glyphPause] }
                glyphColor: statusTop.viewer.ink
                onClicked: statusTop.viewer.setPaused(!statusTop.viewer.paused)
            }
            Button {
                id: more
                visible: !statusTop.person.me
                kind: "icon"
                glyph: Tokens.glyphMore
                glyphColor: statusTop.viewer.ink
                onClicked: muteMenu.under(more, [[statusTop.person.muted ? "Unmute" : "Mute", () => Core.call("inbox.mute_status", { service: statusTop.person.service, sender: statusTop.person.sender, muted: !statusTop.person.muted }, (ok, reply) => {
                    if (!ok)
                        statusTop.viewer.said = reply.msg ?? reply.code ?? ""
                })]], "")
            }
            Button {
                objectName: "inbox.status.close"
                kind: "icon"
                glyph: Tokens.glyphClose
                glyphColor: statusTop.viewer.ink
                onClicked: statusTop.viewer.close()
            }
        }
    }
    Menu { id: muteMenu }
}
