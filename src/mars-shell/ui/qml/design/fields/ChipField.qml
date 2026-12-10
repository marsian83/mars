pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: field

    property var values: []
    property var labels: values
    property var faults: []
    property var tips: []
    property string lead
    property string placeholder
    property var suggestions: []
    property bool shut: false
    property point inputPlace: Qt.point(0, 0)
    readonly property alias typed: textInput.text
    property alias input: textInput
    readonly property bool focused: textInput.activeFocus
    readonly property real lineHeight: Math.max(Tokens.chipHeight, Math.ceil(metrics.height))
    readonly property real padY: (Tokens.fieldHeight - lineHeight) / 2
    readonly property bool quoting: (textInput.text.match(/"/g) ?? []).length % 2 === 1
    readonly property int edge: 1
    readonly property int lineGap: 4
    readonly property int leastInput: 80
    signal keyPressed(var event)

    function focusField(): void { textInput.forceActiveFocus() }
    function add(value: string): void {
        values = values.concat([value])
        textInput.clear()
    }
    function splitOutsideQuotes(text: string): var {
        const parts = []
        let part = ""
        let quoted = false
        for (let i = 0; i < text.length; ++i) {
            const c = text[i]
            if (c === "\\" && quoted && i + 1 < text.length) {
                part += c + text[++i]
                continue
            }
            if (c === "\"")
                quoted = !quoted
            if (!quoted && (c === "," || c === ";")) {
                parts.push(part)
                part = ""
            } else {
                part += c
            }
        }
        parts.push(part)
        return parts.map(value => value.trim()).filter(value => value !== "")
    }
    function commit(): bool {
        const typedValues = splitOutsideQuotes(textInput.text)
        if (typedValues.length === 0)
            return false
        values = values.concat(typedValues)
        textInput.clear()
        return true
    }
    function takeBack(): void {
        const last = values[values.length - 1]
        values = values.slice(0, -1)
        textInput.text = last
        textInput.cursorPosition = last.length
    }
    function placeInput(): void {
        const placed = Array.from(flow.children).filter(item => item.visible && item.width > 0)
        const last = placed[placed.length - 1]
        const end = last ? last.x + last.width + flow.spacing : 0
        const top = last ? last.y : 0
        inputPlace = !last || flow.width - end >= leastInput ? Qt.point(end, top) : Qt.point(0, top + lineHeight + lineGap)
    }
    function steer(event: var): void {
        const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
        const plain = !(event.modifiers & Qt.ControlModifier)
        if (plain && list.visible && event.key === Qt.Key_Escape) {
            shut = true
            event.accepted = true
        } else if (plain && list.steer(event)) {
            return
        } else if ((event.key === Qt.Key_Comma && !quoting) || (enter && plain) || event.key === Qt.Key_Tab) {
            event.accepted = commit() || event.key === Qt.Key_Comma
        } else if (event.key === Qt.Key_Backspace && textInput.text === "" && values.length > 0) {
            takeBack()
            event.accepted = true
        } else if (event.key === Qt.Key_Space && textInput.text === "") {
            event.accepted = true
        }
        if (!event.accepted)
            keyPressed(event)
    }

    implicitWidth: 200
    implicitHeight: ground.height + (list.visible ? Tokens.controlGap + list.height : 0)
    activeFocusOnTab: true

    FontMetrics { id: metrics; font: textInput.font }

    RoundedBox {
        id: ground
        width: field.width
        height: Math.max(Tokens.fieldHeight, field.inputPlace.y + field.lineHeight + 2 * field.padY)
        Concentric.minimum: Tokens.controlCorner(Math.min(height, Tokens.fieldHeight))
        radius: Concentric.largest
        color: Theme.alpha(Theme.fg, field.focused ? Tokens.fillFocus : Tokens.fill)
        border.width: field.edge
        border.color: field.focused ? Theme.alpha(Theme.accent, Tokens.focusAlpha) : Theme.alpha(Theme.accent, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        Behavior on border.color { ColorAnimation { duration: Tokens.stateMs } }

        HoverHandler { cursorShape: Qt.IBeamCursor }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: field.focusField()
        }

        Flow {
            id: flow
            x: Tokens.fieldPad + field.edge
            y: field.padY
            width: ground.width - 2 * x
            spacing: Tokens.controlGap
            onPositioningComplete: field.placeInput()
            onWidthChanged: field.placeInput()

            Txt {
                visible: field.lead !== ""
                height: field.lineHeight
                role: "sub"
                text: field.lead
            }
            Repeater {
                model: field.values.length
                delegate: Item {
                    id: slot
                    required property int index
                    width: Math.min(chip.implicitWidth, flow.width)
                    height: field.lineHeight
                    Chip {
                        id: chip
                        width: parent.width
                        anchors.verticalCenter: parent.verticalCenter
                        text: field.labels[slot.index] ?? field.values[slot.index] ?? ""
                        error: !!field.faults[slot.index]
                        tip: field.tips[slot.index] ?? ""
                    }
                }
            }
        }

        Txt {
            x: flow.x + field.inputPlace.x
            y: flow.y + field.inputPlace.y
            width: flow.width - field.inputPlace.x
            height: field.lineHeight
            visible: field.values.length === 0 && textInput.length === 0 && textInput.preeditText === ""
            text: field.placeholder
            elide: Text.ElideRight
            font: textInput.font
            color: Theme.alpha(Theme.fg, Tokens.placeholderAlpha)
        }

        TextInput {
            id: textInput
            x: flow.x + field.inputPlace.x
            y: flow.y + field.inputPlace.y
            width: flow.width - field.inputPlace.x
            height: field.lineHeight
            focus: true
            clip: true
            verticalAlignment: TextInput.AlignVCenter
            color: Theme.fg
            selectionColor: Tokens.selection
            selectedTextColor: Theme.fg
            font.family: Tokens.fontText
            font.pixelSize: Math.round(Tokens.body * TextZoom.factor)
            font.weight: Tokens.weight
            renderType: Text.NativeRendering
            selectByMouse: true
            cursorDelegate: Item {}
            Keys.onPressed: event => field.steer(event)
            onTextEdited: field.shut = false
            onTextChanged: caret.restart()
            onCursorPositionChanged: caret.restart()
            onActiveFocusChanged: if (!activeFocus) field.commit()

            Caret {
                id: caret
                rect: textInput.cursorRectangle
                on: textInput.activeFocus && textInput.selectedText === "" && !textInput.readOnly
            }
        }
    }

    SuggestionList {
        id: list
        y: ground.height + Tokens.controlGap
        width: field.width
        entries: field.focused && !field.shut ? field.suggestions : []
        onPicked: index => field.add(field.suggestions[index].value)
    }
}
