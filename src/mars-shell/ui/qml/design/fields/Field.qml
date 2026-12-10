pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: field

    property string kind: "field"
    property alias text: textInput.text
    property string placeholder
    property string accessibleName: placeholder
    property bool password: false
    property bool peek: true
    property bool revealed: false
    property bool mono: false
    property alias maxLength: textInput.maximumLength
    property alias validator: textInput.validator
    property alias readOnly: textInput.readOnly
    property alias input: textInput
    property real textAlign: 0
    property real textSize: big ? Tokens.heroText : Tokens.body
    property bool error: false
    property real radius: Tokens.controlCorner(height)
    readonly property bool focused: textInput.activeFocus
    readonly property bool hero: kind === "hero"
    readonly property bool bare: kind === "bare"
    readonly property bool big: hero || bare
    readonly property int barePad: 4
    readonly property bool search: kind === "search" || kind === "hero"
    readonly property bool inline: kind === "inline"
    readonly property int edge: 1
    readonly property int inlinePad: 8
    readonly property int inlineAboveText: 3
    readonly property int searchTextDrop: 1
    readonly property int heroIconTrail: 6

    signal accepted()
    signal edited(string text)
    signal keyPressed(var event)
    signal keyReleased(var event)
    signal cleared()

    function setText(t: string): void {
        textInput.text = t
        textInput.cursorPosition = textInput.length
    }
    function clear(): void { textInput.clear() }
    function selectAll(): void { textInput.selectAll() }
    function selectStem(): void { textInput.select(0, Format.stemLength(textInput.text)) }
    function focusField(): void { textInput.forceActiveFocus() }

    implicitWidth: 200
    implicitHeight: big ? Tokens.heroHeight : inline ? metrics.height + 2 * (inlineAboveText + edge) : Tokens.fieldHeight
    activeFocusOnTab: true

    FontMetrics { id: metrics; font: textInput.font }

    RoundedBox {
        id: ground
        anchors.fill: parent
        visible: !field.big
        Concentric.minimum: field.radius
        radius: Concentric.largest
        color: Theme.alpha(Theme.fg, field.focused && !field.inline ? Tokens.fillFocus : Tokens.fill)
        border.width: field.edge
        border.color: field.inline && field.error ? Theme.red
                    : field.focused || field.inline ? Theme.alpha(Theme.accent, Tokens.focusAlpha) : Theme.alpha(Theme.accent, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        Behavior on border.color { ColorAnimation { duration: Tokens.stateMs } }
    }

    readonly property real pad: (bare ? barePad : hero ? Tokens.heroPad : inline ? inlinePad : Tokens.fieldPad) + (big ? 0 : edge)

    Icon {
        id: lens
        visible: field.search
        x: field.pad
        anchors.verticalCenter: parent.verticalCenter
        name: "system-search-symbolic"
        color: Theme.alpha(Theme.fg, field.hero ? Tokens.heroIconAlpha : Tokens.iconAlpha)
    }

    Item {
        id: box
        x: field.search ? lens.x + lens.width + (field.hero ? Tokens.heroIconGap : Tokens.iconGap) : field.pad
        width: (tail.visible ? tail.x - Tokens.iconGap : field.width - field.pad) - x
        height: parent.height
        clip: true

        Txt {
            id: hint
            anchors.fill: parent
            anchors.topMargin: field.kind === "search" ? field.searchTextDrop : 0
            visible: textInput.length === 0 && textInput.preeditText === ""
            text: field.placeholder
            elide: Text.ElideRight
            horizontalAlignment: field.textAlign > 0.5 ? Text.AlignRight : field.textAlign === 0.5 ? Text.AlignHCenter : Text.AlignLeft
            font: textInput.font
            color: Theme.alpha(Theme.fg, Tokens.placeholderAlpha)
        }

        TextInput {
            id: textInput
            anchors.fill: parent
            anchors.topMargin: field.kind === "search" ? field.searchTextDrop : 0
            focus: true
            verticalAlignment: TextInput.AlignVCenter
            horizontalAlignment: field.textAlign > 0.5 ? TextInput.AlignRight : field.textAlign === 0.5 ? TextInput.AlignHCenter : TextInput.AlignLeft
            color: Theme.fg
            selectionColor: Tokens.selection
            selectedTextColor: Theme.fg
            font.family: field.mono ? Tokens.fontMono : Tokens.fontText
            font.pixelSize: Math.round(field.textSize * TextZoom.factor)
            font.weight: Tokens.weight
            renderType: Text.NativeRendering
            Accessible.name: field.accessibleName
            echoMode: field.password && !field.revealed ? TextInput.Password : TextInput.Normal
            passwordCharacter: "●"
            passwordMaskDelay: 0
            selectByMouse: true
            cursorDelegate: Item {}
            Keys.onPressed: event => field.keyPressed(event)
            Keys.onReleased: event => field.keyReleased(event)
            onAccepted: field.accepted()
            onTextEdited: field.edited(text)
            onTextChanged: caret.restart()
            onCursorPositionChanged: caret.restart()

            Caret {
                id: caret
                rect: textInput.cursorRectangle
                on: textInput.activeFocus && textInput.selectedText === "" && !textInput.readOnly
            }
            HoverHandler { cursorShape: Qt.IBeamCursor }
        }
    }

    Item {
        id: tail
        visible: field.search || (field.password && field.peek)
        x: field.width - field.pad - (field.hero ? field.heroIconTrail : 0) - width
        width: Tokens.iconSize
        height: parent.height

        Icon {
            id: clearIcon
            anchors.centerIn: parent
            visible: field.search && textInput.length > 0
            name: "edit-clear-symbolic"
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: {
                    textInput.clear()
                    field.cleared()
                    field.edited("")
                    textInput.forceActiveFocus()
                }
            }
        }
        Icon {
            id: peekIcon
            anchors.centerIn: parent
            visible: field.password && field.peek
            name: field.revealed ? "view-conceal-symbolic" : "view-reveal-symbolic"
            HoverHandler { cursorShape: Qt.PointingHandCursor }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: field.revealed = !field.revealed
            }
        }
    }
}
