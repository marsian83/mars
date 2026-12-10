pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: chip

    property string variableName
    property string variableValue
    property int matrixRows: 0
    property int matrixColumns: 0
    property bool held: false
    readonly property bool isMatrix: matrixRows > 0 && matrixColumns > 0
    signal clicked()
    signal menuAsked(real x, real y)

    implicitWidth: line.implicitWidth + 2 * Tokens.calculatorVariablePadX
    implicitHeight: Tokens.calculatorVariableHeight
    Accessible.role: Accessible.Button
    Accessible.name: isMatrix ? `${variableName}, ${matrixRows} by ${matrixColumns} matrix` : `${variableName} = ${variableValue}`
    Accessible.onPressAction: chip.clicked()

    Tint {
        width: chip.width
        height: chip.height
        radius: Tokens.pillCorner(height)
        level: hover.hovered || chip.held ? Tokens.selected : Tokens.fill
        firm: tap.pressed ? Tokens.padKeyFillPressed : 0
    }

    Row {
        id: line
        x: Tokens.calculatorVariablePadX
        height: chip.height
        spacing: Tokens.calculatorVariableGap

        Txt {
            height: line.height
            role: "strong"
            font.italic: true
            text: chip.variableName
        }
        MatrixDots {
            visible: chip.isMatrix
            anchors.verticalCenter: parent.verticalCenter
            height: implicitHeight
            rows: chip.matrixRows
            columns: chip.matrixColumns
        }
        Txt {
            id: valueText
            width: Math.min(implicitWidth, Tokens.calculatorVariableValueMost)
            height: line.height
            role: "sub"
            size: Tokens.body
            num: true
            elide: Text.ElideRight
            text: chip.isMatrix ? `${chip.matrixRows}×${chip.matrixColumns}` : `= ${chip.variableValue}`
        }
    }

    TipHover {
        id: hover
        text: valueText.truncated ? chip.variableValue : ""
    }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: chip.clicked()
    }
    SecondaryTap { onAsked: (x, y) => chip.menuAsked(x, y) }
}
