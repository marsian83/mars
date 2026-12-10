pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: meter

    property int score: 0
    property bool shown: false
    property string words
    readonly property color tone: score <= 1 ? Theme.red : score === 2 ? Theme.orange : Theme.green

    spacing: Tokens.gap
    Accessible.role: Accessible.ProgressBar
    Accessible.name: meter.words

    Row {
        anchors.verticalCenter: parent.verticalCenter
        width: meter.width - Tokens.installerStrengthWords - meter.spacing
        spacing: Tokens.controlGap

        Repeater {
            model: Tokens.installerStrengthSteps
            RoundedBox {
                required property int index
                width: (parent.width - (Tokens.installerStrengthSteps - 1) * Tokens.controlGap) / Tokens.installerStrengthSteps
                height: Tokens.installerStrengthBar
                radius: height / 2
                color: meter.shown && index < Math.max(1, meter.score) ? meter.tone : Theme.alpha(Theme.fg, Tokens.fill)
                Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            }
        }
    }
    Txt {
        width: Tokens.installerStrengthWords
        horizontalAlignment: Text.AlignRight
        role: "sub"
        text: meter.shown ? meter.words : ""
    }
}
