pragma ComponentBehavior: Bound
import QtQuick

InboxPage {
    id: page

    required property string service
    required property string draftChat
    required property MailDraft saver
    property bool copiesShown: false
    property var files: []
    property bool sending: false
    property bool filling: false
    property string failure
    title: "New mail"

    signal closed()
    signal sent(string chat)

    readonly property var addressFields: [to, cc, bcc]
    readonly property bool written: subject.text.trim() !== "" || body.text.trim() !== "" || files.length > 0
                                    || addressFields.some(field => field.values.length > 0 || field.typed.trim() !== "")

    function values(): var {
        return { message: "", everyone: false, to: to.values, cc: cc.values, bcc: bcc.values, subject: subject.text,
                 text: body.text, files: files }
    }
    function edited(): void {
        if (filling || sending)
            return
        failure = ""
        saver.edited(values())
    }
    function fill(): void {
        Core.call("inbox.draft", { service: service, chat: draftChat }, (ok, answer) => {
            Core.logged("inbox: draft")(ok, answer)
            if (!ok || page.written)
                return
            page.filling = true
            to.values = answer.to ?? []
            cc.values = answer.cc ?? []
            bcc.values = answer.bcc ?? []
            page.copiesShown = cc.values.length > 0 || bcc.values.length > 0
            subject.text = answer.subject ?? ""
            body.text = answer.text ?? ""
            page.files = answer.files ?? []
            page.filling = false
            page.saver.loaded(page.values())
        })
    }
    function attach(path: string): void { files = files.filter(file => file !== path).concat([path]) }
    function attachDropped(urls: var): void {
        pasted.dropped(urls).forEach(path => attach(path))
    }
    function chooseFile(): void {
        Core.call("inbox.choose_file", { service: service }, (ok, answer) => {
            Core.logged("inbox: choose_file")(ok, answer)
            if (ok && answer.path)
                page.attach(answer.path)
        })
    }
    function unsendable(): string {
        const wrong = addressFields.map(field => field.firstFault()).find(address => address !== "")
        if (wrong !== undefined)
            return `“${wrong}” isn't an address.`
        return addressFields.some(field => field.values.length > 0) ? "" : "Add who it goes to."
    }
    function send(): void {
        if (sending)
            return
        addressFields.forEach(field => field.commit())
        failure = unsendable()
        if (failure !== "")
            return
        const mail = { service: service, to: to.values, cc: cc.values, bcc: bcc.values, subject: subject.text, text: body.text,
                       files: files }
        const draft = saver
        sending = true
        draft.cancel()
        draft.afterSaves(() => Core.call("inbox.compose", Object.assign({ chat: draft.thread() }, mail), (ok, answer) => {
            page.sending = false
            if (ok)
                page.sent(answer.chat ?? "")
            else
                page.notSent(answer)
        }))
    }
    function notSent(answer: var): void {
        Core.logged("inbox: compose")(false, answer)
        edited()
        const why = answer.msg ?? ""
        failure = `Not sent: ${why.charAt(0).toUpperCase() + why.slice(1)}`
    }
    function discard(): void {
        if (!written && saver.thread() === "") {
            closed()
            return
        }
        discardMenu.confirm(discardButton, "Discard", "Discard this mail?", () => page.dropAndClose())
    }
    function dropAndClose(): void {
        saver.discard()
        closed()
    }

    Component.onCompleted: {
        to.focusField()
        if (draftChat !== "")
            fill()
    }
    onFilesChanged: edited()
    Keys.onPressed: event => {
        const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
        if (enter && (event.modifiers & Qt.ControlModifier)) {
            send()
            event.accepted = true
        } else if (event.key === Qt.Key_Escape) {
            closed()
            event.accepted = true
        }
    }

    Menu { id: discardMenu }
    PastedFiles {
        id: pasted
        onTaken: path => page.attach(path)
        onRefused: why => page.failure = why
    }

    DropArea {
        anchors.fill: parent
        onDropped: drop => page.attachDropped(drop.urls)
    }

    Column {
        id: head
        width: parent.width
        spacing: Tokens.fieldGap
        enabled: !page.sending

        Item {
            width: head.width
            height: to.height
            AddressField {
                id: to
                objectName: "inbox.newMail.to"
                width: parent.width - (copiesButton.visible ? copiesButton.width + Tokens.controlGap : 0)
                service: page.service
                lead: "To"
                onValuesChanged: page.edited()
            }
            Button {
                id: copiesButton
                visible: !page.copiesShown
                anchors.right: parent.right
                y: (Tokens.fieldHeight - height) / 2
                text: "Cc Bcc"
                activeFocusOnTab: false
                onClicked: {
                    page.copiesShown = true
                    cc.focusField()
                }
            }
        }
        AddressField {
            id: cc
            visible: page.copiesShown
            width: head.width
            service: page.service
            lead: "Cc"
            onValuesChanged: page.edited()
        }
        AddressField {
            id: bcc
            visible: page.copiesShown
            width: head.width
            service: page.service
            lead: "Bcc"
            onValuesChanged: page.edited()
        }
        Field {
            id: subject
            objectName: "inbox.newMail.subject"
            width: head.width
            placeholder: "Subject"
            onTextChanged: page.edited()
            onAccepted: body.focusField()
        }
    }

    MultilineField {
        id: body
        objectName: "inbox.newMail.body"
        y: head.y + head.height + Tokens.fieldGap
        width: parent.width
        height: Math.max(Tokens.fieldHeight, foot.y - y - Tokens.fieldGap)
        enabled: !page.sending
        placeholder: "Write the mail"
        onTextChanged: page.edited()
        onKeyPressed: event => {
            const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
            if (event.matches(StandardKey.Paste) && pasted.take(true)) {
                event.accepted = true
            } else if (enter && (event.modifiers & Qt.ControlModifier)) {
                page.send()
                event.accepted = true
            }
        }
    }

    Column {
        id: foot
        y: parent.height - height
        width: parent.width

        Repeater {
            model: page.files
            ComposeFile {
                required property string modelData
                width: foot.width
                path: modelData
                onClosed: page.files = page.files.filter(file => file !== modelData)
            }
        }
        Txt {
            width: foot.width
            visible: page.failure !== ""
            topPadding: Tokens.fieldGap
            role: "danger"
            wrapMode: Text.Wrap
            text: page.failure
        }
        Item {
            width: foot.width
            height: actions.height + Tokens.fieldGap
            Button {
                id: attachButton
                y: Tokens.fieldGap + (actions.height - height) / 2
                width: Tokens.composeButton
                height: Tokens.composeButton
                kind: "icon"
                glyph: Tokens.glyphAttach
                glyphSize: Tokens.composeGlyph
                enabled: !page.sending
                activeFocusOnTab: false
                onClicked: page.chooseFile()
                tip: "Attach a file (or drop it here)"
            }
            Row {
                id: actions
                y: Tokens.fieldGap
                anchors.right: parent.right
                spacing: Tokens.controlGap
                Pending { id: working; active: page.sending }
                Spinner {
                    anchors.verticalCenter: parent.verticalCenter
                    visible: working.shown
                    spinning: working.shown
                }
                Button {
                    id: discardButton
                    objectName: "inbox.newMail.discard"
                    filled: true
                    text: "Discard"
                    enabled: !page.sending
                    onClicked: page.discard()
                }
                Button {
                    id: sendButton
                    objectName: "inbox.newMail.send"
                    kind: "primary"
                    text: "Send"
                    enabled: !page.sending
                    onClicked: page.send()
                    tip: "Send (Ctrl+Enter)"
                }
            }
        }
    }
}
