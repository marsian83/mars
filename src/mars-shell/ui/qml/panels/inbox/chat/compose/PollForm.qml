pragma ComponentBehavior: Bound
import QtQuick

ComposeStrip {
    id: form

    signal sent(string question, var options, int selectable)

    property int revision: 0
    readonly property var chosen: {
        void revision
        const out = []
        for (let i = 0; i < options.count; ++i) {
            const text = options.get(i).text.split(/\s+/).join(" ").trim()
            if (text !== "" && !out.includes(text))
                out.push(text)
        }
        return out
    }
    readonly property bool ready: question.text.trim() !== "" && chosen.length >= 2

    visible: false
    closeTip: "Don't ask it (Escape)"
    onClosed: close()

    function open(): void {
        question.clear()
        several.checked = false
        options.clear()
        options.append({ text: "" })
        options.append({ text: "" })
        revision += 1
        visible = true
        question.focusField()
    }
    function close(): bool {
        if (!visible)
            return false
        visible = false
        closed()
        return true
    }
    function send(): void {
        if (!ready)
            return
        visible = false
        sent(question.text.split(/\s+/).join(" ").trim(), chosen, several.checked ? 0 : 1)
    }
    function edited(index: int, text: string): void {
        options.setProperty(index, "text", text)
        revision += 1
        if (index === options.count - 1 && text !== "" && options.count < Tokens.pollMostOptions)
            options.append({ text: "" })
    }

    ListModel { id: options }

    Column {
        width: parent.width
        spacing: Tokens.chatMarkGap
        Row {
            spacing: Tokens.controlGap
            Glyph { text: Tokens.glyphPoll }
            Txt {
                role: "strong"
                text: "Poll"
            }
        }
        Field {
            id: question
            width: parent.width
            placeholder: "Ask a question"
            onAccepted: (optionList.itemAt(0) as Field)?.focusField()
            onKeyPressed: event => form.closeOnEscape(event)
        }
        Repeater {
            id: optionList
            model: options
            delegate: Field {
                id: option
                required property int index
                required property string text
                width: parent.width
                placeholder: `Option ${index + 1}`
                Component.onCompleted: setText(text)
                onEdited: value => form.edited(index, value)
                onAccepted: {
                    const next = (optionList.itemAt(index + 1) as Field)
                    if (form.ready && (!next || next.text === ""))
                        form.send()
                    else if (next)
                        next.focusField()
                }
                onKeyPressed: event => {
                    if (event.key === Qt.Key_Backspace && option.text === "" && options.count > 2 && index < options.count - 1) {
                        const before = Math.max(0, index - 1)
                        options.remove(index)
                        form.revision += 1
                        const previous = optionList.itemAt(before) as Field
                        previous?.focusField()
                        event.accepted = true
                        return
                    }
                    form.closeOnEscape(event)
                }
            }
        }
        Item {
            width: parent.width
            height: Math.max(several.height, sendButton.height) + Tokens.pad
            Switch {
                id: several
                Accessible.name: "Several answers"
                onToggled: on => checked = on
                anchors.bottom: parent.bottom
            }
            Txt {
                anchors.left: several.right
                anchors.leftMargin: Tokens.pad
                anchors.verticalCenter: several.verticalCenter
                role: "sub"
                text: "Several answers"
            }
            Button {
                id: sendButton
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                kind: "primary"
                text: "Send poll"
                enabled: form.ready
                onClicked: form.send()
            }
        }
    }

    function closeOnEscape(event: var): void {
        if (event.key !== Qt.Key_Escape)
            return
        close()
        event.accepted = true
    }
}
