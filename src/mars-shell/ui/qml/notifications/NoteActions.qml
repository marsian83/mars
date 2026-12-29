pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: below

    required property var note
    required property ReplyDrafts drafts
    required property string cardName
    signal action(string key)
    signal copyCode()
    signal replied(string text)

    readonly property var reply: note && note.reply ? note.reply : null
    readonly property string replyState: reply ? reply.state : ""
    readonly property bool writing: reply !== null && (replyState === "sending" || note.id in drafts.texts)
    readonly property bool failed: writing && replyState === "failed"
    readonly property bool sent: replyState === "sent"
    readonly property bool buttonsShown: !!note && !writing && !sent
                                         && (reply !== null || (!!note.actions && note.actions.length > 0) || !!note.code)
    readonly property int above: 8

    function forgetSentDraft(): void {
        if (sent)
            drafts.drop(note.id)
    }

    onSentChanged: forgetSentDraft()
    Component.onCompleted: forgetSentDraft()

    height: buttonsShown ? above + buttons.implicitHeight
          : writing ? above + fieldSlot.height + (failed ? Tokens.controlGap + error.implicitHeight : 0)
          : sent ? above + sentLine.implicitHeight
          : 0

    Flow {
        id: buttons
        visible: below.buttonsShown
        y: below.above
        width: parent.width
        spacing: 6
        PillButton {
            objectName: below.cardName + ".reply"
            visible: below.reply !== null
            action: true
            text: below.reply ? below.reply.label : ""
            onClicked: below.drafts.keep(below.note.id, below.reply.text)
        }
        Repeater {
            model: below.note && below.note.actions ? below.note.actions : []
            PillButton {
                required property var modelData
                objectName: "note.action." + modelData[0]
                action: true
                text: modelData[1]
                onClicked: below.action(modelData[0])
            }
        }
        PillButton {
            objectName: "note.copy"
            visible: !!below.note && !!below.note.code
            action: true
            text: below.note && below.note.code ? "Copy " + below.note.code : ""
            onClicked: below.copyCode()
        }
    }

    Loader {
        id: fieldSlot
        y: below.above
        width: parent.width
        active: below.writing
        sourceComponent: ReplyField {
            objectName: below.cardName + ".field"
            placeholder: below.reply ? below.reply.label : ""
            sending: below.replyState === "sending"
            onTextChanged: below.drafts.keep(below.note.id, text)
            onSent: text => below.replied(text)
            onCancelled: below.drafts.drop(below.note.id)
            readonly property var draft: below.drafts.texts[below.note.id]
            onDraftChanged: {
                if (draft === undefined || draft === text)
                    return
                text = draft
                input.cursorPosition = input.length
            }
            Component.onCompleted: {
                text = below.drafts.texts[below.note.id] || below.reply.text
                input.cursorPosition = input.length
                focusField()
            }
        }
    }
    Txt {
        id: error
        visible: below.failed
        y: fieldSlot.y + fieldSlot.height + Tokens.controlGap
        width: parent.width
        role: "danger"
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        maximumLineCount: 2
        elide: Text.ElideRight
        text: below.reply ? below.reply.error : ""
    }
    StateLine {
        id: sentLine
        visible: below.sent
        y: below.above
        dot: "on"
        word: "Sent"
    }
}
