pragma ComponentBehavior: Bound
import QtQuick
import Mars.Calculator

FocusScope {
    id: display

    required property bool wraps
    required property string angleName
    required property string formatName
    required property string memory
    required property bool dimmed
    required property bool live
    required property string lead
    required property string other
    required property string full
    required property string error
    required property string echo
    required property matrixCells grid
    required property string saveName
    property alias edit: line.edit
    property string note
    readonly property bool gridShown: grid.shown && error === ""
    signal saveAsked()
    signal variableInserted(string name)
    signal matrixPicked(string name, int rows, int columns, list<string> cells)
    signal variableMenuAsked(VariableChip chip, real x, real y)
    signal angleCycled()
    signal formatCycled()
    signal memoryPicked()
    signal swapAsked()
    signal backAsked()
    signal keyPressed(KeyEvent event)
    signal keyReleased(KeyEvent event)

    implicitHeight: Tokens.calculatorDisplayTop + lines.implicitHeight + Tokens.calculatorDisplayBottom

    function apply(change: textChange): void {
        if (change.to > change.from)
            edit.remove(change.from, change.to)
        if (change.text !== "")
            edit.insert(change.from, change.text)
        if (change.selectionStart === change.selectionEnd)
            edit.cursorPosition = change.selectionStart
        else
            edit.select(change.selectionStart, change.selectionEnd)
    }
    function refuse(): void { shake.play() }
    function settle(): void {
        result.settle()
        matrixResult.settle()
    }

    Shake { id: shake; kick: Tokens.shakeKickText; around: line; corner: Tokens.small }

    ShortNumber {
        id: shortLead
        number: display.lead
        roomInDigits: result.digitRoom
    }

    Column {
        id: lines
        x: Tokens.calculatorDisplayX
        y: Tokens.calculatorDisplayTop
        width: display.width - 2 * Tokens.calculatorDisplayX

        Row {
            x: -angle.padX
            height: Tokens.calculatorChipsHeight

            DisplayChip {
                id: angle
                anchors.verticalCenter: parent.verticalCenter
                text: display.angleName
                tip: "Angle"
                onClicked: display.angleCycled()
            }
            DisplayChip {
                anchors.verticalCenter: parent.verticalCenter
                text: display.formatName
                tip: "Number format"
                onClicked: display.formatCycled()
            }
            DisplayChip {
                visible: display.memory !== ""
                anchors.verticalCenter: parent.verticalCenter
                on: true
                text: `M ${display.memory}`
                onClicked: display.memoryPicked()
            }
        }

        EchoLine {
            id: echoLine
            width: lines.width

            MathView {
                width: echoLine.width
                height: echoLine.height
                tex: display.echo
                color: echoLine.ink
                fontFamily: echoLine.family
                pixelSize: echoLine.pixelSize
            }
        }

        ExpressionLine {
            id: line
            width: lines.width
            focus: true
            wraps: display.wraps
            dimmed: display.dimmed
            transform: Translate { x: shake.offset }
            onKeyPressed: event => display.keyPressed(event)
            onKeyReleased: event => display.keyReleased(event)
        }

        ResultLine {
            id: result
            visible: !display.gridShown
            width: lines.width
            live: display.live
            lead: display.lead
            abridged: shortLead.scientific
            other: display.other
            full: display.full
            error: display.error
            onSwapAsked: display.swapAsked()
        }

        MatrixResult {
            id: matrixResult
            visible: display.gridShown
            width: lines.width
            least: result.implicitHeight
            live: display.live
            columns: display.grid.columns
            cells: display.grid.cells
            saveName: display.saveName
            onSaveAsked: display.saveAsked()
        }

        VariableStrip {
            width: lines.width
            height: implicitHeight
            onInserted: name => display.variableInserted(name)
            onMatrixPicked: (name, rows, columns, cells) => display.matrixPicked(name, rows, columns, cells)
            onMenuAsked: (chip, x, y) => display.variableMenuAsked(chip, x, y)
        }
    }

    Txt {
        visible: display.note !== ""
        x: lines.x + lines.width - width
        y: lines.y
        width: Math.min(implicitWidth, lines.width / 2)
        height: Tokens.calculatorChipsHeight
        role: "caption"
        elide: Text.ElideRight
        text: display.note
    }

    TouchSwipe {
        onSwiped: direction => {
            if (direction < 0)
                display.backAsked()
        }
    }
}
