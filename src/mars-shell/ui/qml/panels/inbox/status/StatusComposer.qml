pragma ComponentBehavior: Bound
import QtQuick

DarkStage {
    id: composer
    property string service: ""
    property int hue: 0
    property string path: ""
    property string said: ""
    property bool textPosts: true
    property var posting: null
    readonly property bool writing: textPosts && path === ""
    readonly property bool postable: path !== "" || (textPosts && card.typed.trim() !== "")

    visible: false

    function show(on: string, texts: bool): void {
        service = on
        textPosts = texts
        path = ""
        said = ""
        posting = null
        caption.text = ""
        card.clear()
        hue = (hue + 1) % Tokens.statusColours.length
        visible = true
        if (writing)
            card.focusField()
    }
    function close(): void { visible = false }
    function stepColour(): void {
        hue = (hue + 1) % Tokens.statusColours.length
        card.focusField()
    }
    function pickFile(): void {
        Core.call("inbox.pick_file", { purpose: "status" }, (ok, reply) => {
            if (ok && reply.path)
                composer.path = reply.path
            else if (!ok)
                composer.said = reply.msg ?? reply.code ?? ""
        })
    }
    function post(): void {
        if (!postable || posting)
            return
        const what = path !== "" ? { service: service, path: path, caption: caption.text.trim() }
                                 : { service: service, text: card.typed.trim(), background: Tokens.statusColours[hue] }
        said = ""
        posting = what
        Core.call("inbox.status_post", what, (ok, reply) => {
            if (composer.posting !== what)
                return
            composer.posting = null
            if (ok)
                composer.close()
            else
                composer.said = reply.msg ?? reply.code ?? ""
        })
    }

    FocusScope {
        anchors.fill: parent
        focus: composer.visible
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Escape) {
                composer.close()
                event.accepted = true
            }
        }

        Item {
            id: heading
            x: Tokens.statusTopX
            y: Tokens.statusTopAbove
            width: parent.width - 2 * x
            height: buttons.height
            Txt { anchors.verticalCenter: parent.verticalCenter; role: "title"; color: composer.ink; text: "My status" }
            Row {
                id: buttons
                anchors.right: parent.right
                spacing: Tokens.controlGap
                Button { visible: composer.writing; kind: "icon"; glyph: Tokens.glyphPalette; glyphColor: composer.ink; onClicked: composer.stepColour() }
                Button { kind: "icon"; glyph: Tokens.glyphImage; glyphColor: composer.ink; onClicked: composer.pickFile() }
                Button { objectName: "inbox.compose.close"; kind: "icon"; glyph: Tokens.glyphClose; glyphColor: composer.ink; onClicked: composer.close() }
            }
        }

        TextCard {
            id: card
            visible: composer.writing
            anchors.horizontalCenter: parent.horizontalCenter
            y: heading.y + heading.height + Tokens.statusStageY + Tokens.chatTailGap
            height: foot.y - y - Tokens.statusStageY
            width: Math.min(parent.width - 2 * Tokens.statusStageX, height * upright)
            editable: true
            hint: "Type a status"
            ground: Tokens.statusColours[composer.hue]
        }
        Column {
            visible: !composer.textPosts && composer.path === ""
            anchors.centerIn: parent
            spacing: Tokens.pad
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "sub"
                color: composer.subInk
                text: "Pick a photo or a video to post"
            }
            PillButton {
                objectName: "inbox.compose.pick"
                anchors.horizontalCenter: parent.horizontalCenter
                large: true
                glyph: Tokens.glyphImage
                text: "Choose…"
                onClicked: composer.pickFile()
            }
        }
        RoundImage {
            visible: composer.path !== ""
            x: Tokens.statusStageX
            y: card.y
            width: parent.width - 2 * x
            height: card.height
            radius: Tokens.card
            fillMode: Image.PreserveAspectFit
            source: Shell.fileUrl(composer.path)
        }

        Column {
            id: foot
            anchors.bottom: parent.bottom
            width: parent.width
            spacing: Tokens.chatTailGap
            bottomPadding: Tokens.statusFootBelow
            Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: Tokens.chatTailGap
                Field {
                    id: caption
                    visible: composer.path !== ""
                    width: Tokens.statusReplyWidth
                    placeholder: "Add a caption"
                    onAccepted: composer.post()
                }
                PillButton {
                    objectName: "inbox.compose.post"
                    large: true
                    kind: "go"
                    text: composer.posting ? "Posting…" : "Post"
                    enabledPill: composer.postable && !composer.posting
                    onClicked: composer.post()
                }
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "sub"
                color: composer.subInk
                text: composer.said
            }
        }
    }
}
