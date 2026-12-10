pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: field

    property alias text: edit.text
    property string placeholder
    property int lines: Tokens.multilineLines
    property alias input: edit
    readonly property bool focused: edit.activeFocus
    readonly property real lineHeight: Math.ceil(metrics.height)
    readonly property int edge: 1
    readonly property int padAbove: 5
    readonly property int textInset: 11
    readonly property int textTop: 6
    signal keyPressed(var event)

    function focusField(): void { edit.forceActiveFocus() }
    function insert(t: string): void { edit.insert(edit.cursorPosition, t) }
    function clear(): void { edit.clear() }

    implicitWidth: 200
    implicitHeight: Math.min(Math.max(edit.contentHeight, lineHeight), lineHeight * lines) + 2 * (padAbove + edge)

    FontMetrics { id: metrics; font: edit.font }

    RoundedBox {
        anchors.fill: parent
        Concentric.minimum: Tokens.controlCorner(Math.min(height, Tokens.fieldHeight))
        radius: Concentric.largest
        color: Theme.alpha(Theme.fg, field.focused ? Tokens.fillFocus : Tokens.fill)
        border.width: field.edge
        border.color: field.focused ? Theme.alpha(Theme.accent, Tokens.focusAlpha) : Theme.alpha(Theme.accent, 0)
        Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        Behavior on border.color { ColorAnimation { duration: Tokens.stateMs } }
    }

    Txt {
        x: field.textInset
        y: field.textTop
        width: parent.width - 2 * field.textInset
        height: field.lineHeight
        visible: edit.length === 0 && edit.preeditText === ""
        text: field.placeholder
        elide: Text.ElideRight
        color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
    }

    Flickable {
        id: flick
        x: field.textInset
        y: field.textTop
        width: parent.width - 2 * field.textInset
        height: parent.height - 2 * field.textTop
        contentWidth: width
        contentHeight: edit.contentHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height

        function keepInSight(r: rect): void {
            if (r.y < contentY)
                contentY = r.y
            else if (r.y + r.height > contentY + height)
                contentY = r.y + r.height - height
        }

        TextEdit {
            id: edit
            width: flick.width
            focus: true
            wrapMode: TextEdit.Wrap
            color: Theme.fg
            selectionColor: Tokens.selection
            selectedTextColor: Theme.fg
            font.family: Tokens.fontText
            font.pixelSize: Math.round(Tokens.body * TextZoom.factor)
            font.weight: Tokens.weight
            renderType: Text.NativeRendering
            selectByMouse: true
            cursorDelegate: Item {}
            Keys.onPressed: event => field.keyPressed(event)
            onCursorRectangleChanged: {
                flick.keepInSight(cursorRectangle)
                caret.restart()
            }
            onTextChanged: caret.restart()

            Caret {
                id: caret
                rect: edit.cursorRectangle
                on: edit.activeFocus && edit.selectedText === "" && !edit.readOnly
            }
            HoverHandler { cursorShape: Qt.IBeamCursor }
        }
    }
}
