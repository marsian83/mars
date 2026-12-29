pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: composing

    required property ChatView chatView
    property bool attachable: true
    property var drafts: ({})
    property string key
    property var replying: null
    property var editing: null
    property string attachment
    property bool recording: false
    property bool sending: false
    property int recordedSeconds: 0
    property string said
    property var picked: []
    property bool everyone: false
    property var files: []
    property var landing: []
    property bool alsoInChat: false

    readonly property bool mail: chatView.mail
    readonly property MultilineField field: row.field
    readonly property string typed: field.text
    readonly property bool forming: poll.visible || place.visible
    readonly property var held: mail ? files : attachment !== "" ? [attachment] : []
    readonly property bool ready: typed.trim() !== "" || held.length > 0 || recording
    readonly property bool schedulable: !!chatView.chatState.schedules && editing === null && replying === null && attachment === "" && !mail
                                        && !(chatView.inReplies && alsoInChat)
    readonly property bool micShown: !ready && editing === null && !mail && !chatView.inReplies
    readonly property string alsoWords: ["dm", "group-dm"].includes(chatView.chat.kind) ? "Also send as direct message"
                                      : `Also send to ${chatView.pageState.chat_name ?? chatView.chat.name ?? ""}`

    implicitHeight: column.implicitHeight

    function focusField(): void { field.focusField() }
    function say(text: string): void { said = text }
    function setText(text: string): void { typing.quietly(() => { field.text = text }) }
    function placed(extra: var): var {
        return chatView.inPlace(chatView.inReplies ? Object.assign({ in_chat: alsoInChat }, extra) : extra)
    }

    function switchTo(newKey: string): void {
        replyDraft.leave()
        const kept = Object.assign({}, drafts)
        if (key !== "" && typed.trim() !== "")
            kept[key] = typed
        else
            delete kept[key]
        clear()
        setText(kept[newKey] ?? "")
        delete kept[newKey]
        drafts = kept
        mentionList.forget()
        emojiList.forget()
        history.reset()
        key = newKey
    }
    function recall(older: bool): bool {
        if (editing !== null)
            return false
        return typing.quietly(() => older ? history.older() : history.newer())
    }
    function sendOff(): void {
        sending = true
        clear()
        sending = false
    }
    function clear(): void {
        if (recording)
            endRecording(false)
        typing.quietly(() => field.clear())
        attachment = ""
        files = []
        landing = []
        everyone = false
        alsoInChat = false
        replying = null
        editing = null
        said = ""
        picked = []
        poll.close()
        place.close()
        linkPreview.drop()
    }
    function stepBack(): bool {
        if (poll.close() || place.close() || mentionList.shut() || emojiList.shut())
            return true
        if (replying === null && editing === null && held.length === 0 && !recording)
            return false
        replying = null
        if (editing !== null) {
            editing = null
            field.clear()
        }
        if (recording)
            endRecording(false)
        attachment = ""
        files = []
        return true
    }
    function replyTo(message: var, toEveryone: bool): void {
        editing = null
        replying = message
        everyone = toEveryone
        focusField()
    }
    function edit(message: var): void {
        replying = null
        attachment = ""
        editing = message
        picked = (message.mentions ?? []).map((name, i) => ({ name: name, id: (message.mention_ids ?? [])[i] ?? "" }))
        setText(message.text ?? "")
        field.input.cursorPosition = field.text.length
        focusField()
    }
    function attach(path: string): void {
        if (mail)
            files = files.filter(file => file !== path).concat([path])
        else
            attachment = path
        editing = null
        focusField()
    }
    function attachDropped(urls: var): void {
        const paths = Array.from(urls).map(url => Shell.localPath(url)).filter(path => path !== "")
        if (paths.length === 0)
            return say("Not attached: only files on this computer can be dropped here")
        landing = paths
        landOnceKnown()
    }
    function landOnceKnown(): void {
        if (landing.length === 0 || chatView.chat.id !== chatView.chatId)
            return
        const paths = landing
        landing = []
        for (const path of mail ? paths : paths.slice(0, 1))
            attach(path)
    }
    function pasteHeld(): bool {
        return pasted.take(mail)
    }
    function letGo(path: string): void {
        if (mail)
            files = files.filter(file => file !== path)
        else
            attachment = ""
    }
    function send(): void {
        if (recording)
            return endRecording(true)
        const text = typed.trim()
        if (mail)
            return sendMail(text)
        if (editing !== null)
            return sendEdit(text)
        if (text === "" && attachment === "")
            return
        const sent = { text: text, mentions: picked, reply_to: replying ? replying.id : "", preview: linkPreview.wantedWithSend(),
                       path: attachment, group: replying?.group ?? "", quoted: replying?.group ? replying.text ?? "" : "" }
        const verb = attachment !== "" ? "send_file" : "send"
        const before = { key: key, replying: replying }
        history.remember(text)
        sendOff()
        chatView.followEnd()
        typing.sent()
        Core.call(`inbox.${verb}`, chatView.args(placed(sent)), (ok, answer) => {
            if (!ok)
                composing.putBack(verb, sent, answer, before)
        })
    }
    function offerLater(under: Item): void {
        if (!schedulable || typed.trim() === "")
            return
        later.ask(under, "Send later", "Schedule", at => composing.sendAt(at))
    }
    function sendAt(at: real): void {
        const text = typed.trim()
        const sent = { text: text, mentions: picked, at: at }
        history.remember(text)
        sendOff()
        typing.sent()
        Core.call("inbox.schedule", chatView.args(placed(sent)), (ok, answer) => {
            if (ok) {
                composing.say(`Scheduled for ${Format.dateTime(new Date(at * 1000))}`)
                return
            }
            Core.logged("inbox: schedule")(false, answer)
            if (composing.typed === "") {
                composing.setText(sent.text)
                composing.picked = sent.mentions
            }
            composing.say(`Not scheduled: ${answer.msg ?? ""}`)
        })
    }
    function sendMail(text: string): void {
        if (text === "" && files.length === 0)
            return
        const sent = { message: replying ? replying.id : "", text: text, everyone: everyone, files: files }
        const asked = chatView.args(sent)
        const before = { key: key, replying: replying }
        clear()
        replyDraft.sent()
        chatView.followEnd()
        replyDraft.afterSaves(() => Core.call("inbox.reply", asked, (ok, answer) => {
            if (!ok)
                composing.putBack("reply", sent, answer, before)
        }))
    }
    function putBack(verb: string, sent: var, answer: var, before: var): void {
        Core.logged(`inbox: ${verb}`)(false, answer)
        if (key !== before.key) {
            if (sent.text !== "" && !drafts[before.key])
                drafts = Object.assign({}, drafts, { [before.key]: sent.text })
        } else if (typed === "" && held.length === 0 && replying === null) {
            setText(sent.text)
            attachment = sent.path ?? ""
            files = sent.files ?? []
            everyone = !!sent.everyone
            replying = before.replying
            if (answer.detail?.message)
                chatView.dropUnsent({ id: answer.detail.message })
        }
        say(`Not sent: ${answer.msg ?? ""}`)
    }
    function sendEdit(text: string): void {
        const message = editing
        const mentioned = picked
        clear()
        if (text !== "" && text !== (message.text ?? "").trim())
            chatView.act("edit", { message: message.id, text: text, mentions: mentioned }, null, null)
    }
    function startRecording(): void {
        recording = true
        recordedSeconds = 0
        chatView.act("record", placed({}), null, null)
    }
    function endRecording(send: bool): void {
        recording = false
        if (send)
            chatView.followEnd()
        chatView.act("stop_recording", { send: send }, null, null)
    }

    onTypedChanged: if (typed !== "") said = ""
    Connections {
        target: composing.chatView
        function onChatChanged(): void { composing.landOnceKnown() }
    }

    Timer {
        interval: Tokens.clockTickMs
        repeat: true
        running: composing.recording
        onTriggered: composing.recordedSeconds += 1
    }
    ScheduleMenu { id: later }
    PastedFiles {
        id: pasted
        onTaken: path => composing.attach(path)
        onRefused: why => composing.say(`Not attached: ${why}`)
    }
    ReplyDraft {
        id: replyDraft
        composer: composing
    }
    ComposeHistory {
        id: history
        rows: composing.chatView.threadRows.rows
        field: composing.field
    }
    ComposeTyping {
        id: typing
        chatView: composing.chatView
        typed: composing.typed
        quiet: composing.editing !== null || composing.mail
    }
    LinkPreview {
        id: linkPreview
        chatView: composing.chatView
        typed: composing.typed
        wanted: composing.editing === null && composing.attachment === "" && !composing.mail
    }

    Column {
        id: column
        width: composing.width
        MentionList {
            id: mentionList
            width: column.width
            chatView: composing.chatView
            field: composing.field
            onChosen: (name, id) => composing.picked = composing.picked.concat([{ name: name, id: id }])
        }
        EmojiOffer {
            id: emojiList
            width: column.width
            field: composing.field
        }
        Item {
            visible: composing.mail
            width: column.width
            implicitHeight: replyChoice.implicitHeight + Tokens.messageGap
            Segmented {
                id: replyChoice
                activeFocusOnTab: false
                y: Tokens.messageGap
                choices: [{ key: "sender", name: "Reply" }, { key: "everyone", name: "Reply all" }]
                chosen: composing.everyone ? "everyone" : "sender"
                onPicked: key => {
                    composing.everyone = key === "everyone"
                    composing.focusField()
                }
            }
        }
        ComposeStrips {
            width: column.width
            composer: composing
            preview: linkPreview
        }
        PollForm {
            id: poll
            width: column.width
            onSent: (question, options, selectable) => {
                composing.focusField()
                composing.chatView.act("send_poll", { question: question, options: options, selectable: selectable }, null, null)
            }
            onClosed: composing.focusField()
        }
        PlaceForm {
            id: place
            width: column.width
            chatView: composing.chatView
            onClosed: composing.focusField()
        }
        ComposeRow {
            id: row
            visible: !composing.forming
            width: column.width
            composer: composing
            mentions: mentionList
            emojiOffer: emojiList
            onPollAsked: {
                composing.replying = null
                composing.editing = null
                poll.open()
            }
            onPlaceAsked: {
                composing.replying = null
                composing.editing = null
                poll.close()
                place.open()
            }
        }
        CheckLine {
            visible: composing.chatView.inReplies
            width: Math.min(implicitWidth, column.width)
            activeFocusOnTab: false
            text: composing.alsoWords
            chosen: composing.alsoInChat
            onToggled: {
                composing.alsoInChat = !composing.alsoInChat
                composing.focusField()
            }
        }
    }
}
