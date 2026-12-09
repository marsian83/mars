pragma ComponentBehavior: Bound
import QtQuick

WindowDialog {
    id: dialog

    property string text
    property string action
    property string cancelText: "Cancel"
    property string alternative
    property var whenAnswered: null
    property var whenAlternative: null
    property bool destroys: false
    property var waiting: []

    readonly property int askWidth: 380

    function ask(heading: string, words: string, actionName: string, then: var): void {
        put({ heading: heading, words: words, actionName: actionName, answered: ifConfirmed(then), destroying: false })
    }
    function askBeforeDestroying(heading: string, words: string, actionName: string, then: var): void {
        put({ heading: heading, words: words, actionName: actionName, answered: ifConfirmed(then), destroying: true })
    }
    function ifConfirmed(then: var): var {
        return confirmed => { if (confirmed) then() }
    }
    function askWithAnswer(heading: string, words: string, actionName: string, answered: var): void {
        put({ heading: heading, words: words, actionName: actionName, answered: answered, destroying: false })
    }
    function askWithAlternative(heading: string, words: string, actionName: string, then: var, alternativeName: string, otherwise: var): void {
        put({ heading: heading, words: words, actionName: actionName, answered: ifConfirmed(then), destroying: false, alternativeName: alternativeName, otherwise: otherwise })
    }
    function put(question: var): void {
        if (isOpen)
            waiting = waiting.concat([question])
        else
            show(question)
    }
    function show(question: var): void {
        destroys = question.destroying
        title = question.heading
        text = question.words
        action = question.actionName
        whenAnswered = question.answered
        alternative = question.alternativeName ?? ""
        whenAlternative = question.otherwise ?? null
        open()
    }
    function showNext(): void {
        if (isOpen || waiting.length === 0)
            return
        const next = waiting[0]
        waiting = waiting.slice(1)
        show(next)
    }
    function settle(confirmed: bool): void {
        const answered = whenAnswered
        whenAnswered = null
        whenAlternative = null
        close()
        if (answered)
            answered(confirmed)
        showNext()
    }
    function takeAlternative(): void {
        if (!isOpen)
            return
        const otherwise = whenAlternative
        whenAnswered = null
        whenAlternative = null
        close()
        if (otherwise)
            otherwise()
        showNext()
    }
    function withdraw(): void {
        settle(false)
    }
    function finish(confirmed: bool): void {
        if (isOpen)
            settle(confirmed)
    }

    cardWidth: alternative === "" ? askWidth : Tokens.windowDialogWidth
    firstFocus: destroys ? cancelButton : alternative !== "" ? alternativeButton : confirmButton
    onDismissed: settle(false)

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        text: dialog.text
    }
    buttons: [
        Button {
            id: cancelButton
            kind: "plain"
            filled: true
            text: dialog.cancelText
            onClicked: dialog.finish(false)
        },
        Button {
            id: alternativeButton
            visible: dialog.alternative !== ""
            kind: "primary"
            text: dialog.alternative
            onClicked: dialog.takeAlternative()
        },
        Button {
            id: confirmButton
            kind: dialog.destroys || dialog.alternative !== "" ? "plain" : "primary"
            filled: dialog.destroys || dialog.alternative !== ""
            tone: dialog.destroys ? "danger" : ""
            text: dialog.action
            onClicked: dialog.finish(true)
        }
    ]
}
