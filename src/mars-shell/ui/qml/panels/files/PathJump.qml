pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: jump

    required property FileBrowser browser
    property bool shown: false
    readonly property var noAnswer: ({ folder: null, rest: "", target: null, folders: [] })
    property var answer: noAnswer
    property int current: -1
    property var picked: null
    property string answeredText: ""
    property bool goesWhenAnswered: false

    function show(startText: string): void {
        shown = true
        picked = null
        answer = noAnswer
        answeredText = ""
        field.setText(startText)
        field.focusField()
        resolve(startText)
    }
    function showHere(): void {
        if (!shown)
            show(browser.jumpStart)
        field.selectAll()
    }
    function hide(): void {
        shown = false
        goesWhenAnswered = false
        browser.focusList()
    }
    function resolve(text: string): void {
        current = -1
        goesWhenAnswered = false
        if (picked && !text.startsWith(picked.shown))
            picked = null
        const ask = picked ? { under: picked.path, text: text.slice(picked.shown.length) } : { text: text }
        Core.call("files.resolve", ask, (ok, reply) => {
            if (field.text !== text)
                return
            jump.answer = ok ? reply : Object.assign({ refusal: reply.msg ?? reply.code ?? "" }, jump.noAnswer)
            jump.answeredText = text
            if (jump.goesWhenAnswered)
                jump.go()
        })
    }
    function connect(address: string): void {
        hide()
        browser.connect(address)
    }
    function complete(): void {
        const folders = answer.folders ?? []
        const pick = folders[Math.max(0, current)]
        if (!pick)
            return
        picked = { path: pick.path, shown: Shell.shownPath(pick.path) + "/" }
        field.setText(picked.shown)
        resolve(field.text)
    }
    function stepSuggestion(by: int): void {
        goesWhenAnswered = false
        current = Math.max(-1, Math.min((answer.folders ?? []).length - 1, current + by))
    }
    function go(): void {
        if (current < 0 && answeredText !== field.text) {
            goesWhenAnswered = true
            return
        }
        if (answer.address && browser.canConnect) {
            connect(answer.address)
            return
        }
        const folders = answer.folders ?? []
        const file = current < 0 && answer.target && answer.target_is_folder === false ? answer.target : null
        const where = current >= 0 ? folders[current]?.path : answer.target ?? answer.folder
        const missing = current < 0 && !answer.target && answer.folder ? answer.rest : ""
        hide()
        if (file)
            browser.goToFile(answer.folder, file)
        else if (where)
            browser.goTo(where)
        if (answer.refusal)
            browser.notice = answer.refusal
        else if (missing !== "")
            browser.notice = `Couldn't find “${missing}” in “${browser.placeName(answer.folder)}”`
    }

    visible: shown

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onPressed: Qt.callLater(jump.hide)
    }
    Glass {
        id: card
        anchors.horizontalCenter: parent.horizontalCenter
        y: Tokens.pad
        width: Math.min(Tokens.pickerJumpWidth, jump.width - 2 * Tokens.pad)
        packed: true
        padded: true
        blurred: false
        ground: 1

        Column {
            width: card.width - 2 * (Tokens.pad + card.hairline)
            Field {
                id: field
                width: parent.width
                input.persistentSelection: true
                onEdited: text => jump.resolve(text)
                onAccepted: jump.go()
                onKeyPressed: event => {
                    const step = ListKeys.step(event)
                    if (event.key === Qt.Key_Escape)
                        jump.hide()
                    else if (event.key === Qt.Key_Tab)
                        jump.complete()
                    else if (step !== 0)
                        jump.stepSuggestion(step)
                    else
                        return
                    event.accepted = true
                }
            }
            ListRow {
                visible: !!jump.answer.address && jump.browser.canConnect && jump.answeredText === field.text
                padX: Tokens.relatedGap
                held: true
                onClicked: jump.connect(jump.answer.address)
                SideLabel {
                    glyph: Tokens.placeGlyph("network")
                    text: `Connect to ${jump.answer.address ?? ""}`
                }
            }
            Repeater {
                model: (jump.answer.folders ?? []).slice(0, Tokens.pickerJumpSuggestions)
                ListRow {
                    id: suggestion
                    required property var modelData
                    required property int index
                    padX: Tokens.relatedGap
                    held: jump.current === index
                    onClicked: {
                        jump.current = index
                        jump.go()
                    }
                    Row {
                        spacing: Tokens.iconGap
                        Glyph { text: Tokens.glyphFolder; font.pixelSize: Tokens.iconSize; tone: "accent" }
                        Txt { text: suggestion.modelData.name }
                    }
                }
            }
        }
    }
}
