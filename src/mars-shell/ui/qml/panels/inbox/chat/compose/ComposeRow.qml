pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: row

    required property Composer composer
    required property MentionList mentions
    required property EmojiOffer emojiOffer
    readonly property alias field: field
    signal pollAsked()
    signal placeAsked()

    topPadding: Tokens.messageGap
    spacing: Tokens.controlGap

    function chooseFile(): void {
        composer.chatView.act("choose_file", {}, answer => {
            if (answer.path)
                row.composer.attach(answer.path)
        }, null)
    }

    Menu { id: attachMenu }

    Button {
        id: attach
        visible: row.composer.attachable
        anchors.bottom: parent.bottom
        width: Tokens.composeButton
        height: Tokens.composeButton
        kind: "icon"
        glyph: Tokens.glyphAttach
        glyphSize: Tokens.composeGlyph
        activeFocusOnTab: false
        onClicked: row.composer.mail || row.composer.chatView.inReplies ? row.chooseFile()
                                     : attachMenu.under(attach, [["Photo or file…", () => row.chooseFile()],
                                                                 ["Camera…", () => row.composer.chatView.openCamera()], ["Poll…", () => row.pollAsked()],
                                                                 ["Contact…", () => row.composer.chatView.shareContact()],
                                                                 ["Place…", () => row.placeAsked()]], "")
        tip: row.composer.mail || row.composer.chatView.inReplies ? "Attach a file (or drop it here)"
                                                                  : "Send a photo or a file (or drop it here), one from the camera, a poll, a contact or a place"
    }
    MultilineField {
        id: field
        objectName: "inbox.thread.field"
        width: row.width - x - Tokens.composeButton - row.spacing
        lines: row.composer.mail && !row.composer.chatView.narrow ? Tokens.mailReplyLines : Tokens.composeLines
        focus: true
        placeholder: row.composer.said !== "" ? row.composer.said
                   : row.composer.mail ? (row.composer.everyone ? "Reply to everyone" : "Reply")
                   : row.composer.attachment !== "" ? "Add a caption" : "Message"
        onKeyPressed: event => {
            if (event.matches(StandardKey.Paste) && row.composer.pasteHeld()) {
                event.accepted = true
                return
            }
            if (row.emojiOffer.key(event) || (!row.composer.mail && row.mentions.key(event)))
                return
            const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
            if (event.key === Qt.Key_F && (event.modifiers & Qt.ControlModifier)) {
                row.composer.chatView.openFind()
                event.accepted = true
            } else if (row.composer.mail) {
                if (enter && (event.modifiers & Qt.ControlModifier)) {
                    row.composer.send()
                    event.accepted = true
                }
            } else if ((event.key === Qt.Key_Up || event.key === Qt.Key_Down) && event.modifiers === Qt.NoModifier) {
                event.accepted = row.composer.recall(event.key === Qt.Key_Up)
            } else if (enter && !(event.modifiers & Qt.ShiftModifier)) {
                row.composer.send()
                event.accepted = true
            }
        }
    }
    Button {
        id: action
        readonly property bool records: row.composer.micShown
        readonly property bool sendsLater: !records && row.composer.schedulable
        objectName: "inbox.thread.action"
        enabled: records || row.composer.ready
        anchors.bottom: parent.bottom
        width: Tokens.composeButton
        height: Tokens.composeButton
        kind: "icon"
        glyph: records ? Tokens.glyphMic : Tokens.glyphSend
        swap: GlyphSwap {
            among: [Tokens.glyphMic, Tokens.glyphSend]
            drawing: row.composer.sending ? sendOff : null
        }
        glyphSize: Tokens.composeGlyph
        activeFocusOnTab: false
        onClicked: records ? row.composer.startRecording() : row.composer.send()
        tip: records ? "Record a voice message"
           : row.composer.mail ? "Send (Ctrl+Enter)"
           : sendsLater ? "Send (Enter). Right-click or hold to send later"
           : "Send (Enter)"
        SecondaryTap {
            parent: action.hits
            enabled: action.sendsLater
            onAsked: row.composer.offerLater(action)
        }
        TapHandler {
            parent: action.hits
            enabled: action.sendsLater
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onLongPressed: row.composer.offerLater(action)
        }
    }
    Component { id: sendOff; SendOff {} }
}
