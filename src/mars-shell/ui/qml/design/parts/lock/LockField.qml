pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: field

    property bool checking: false
    property bool closed: false
    required property real dot
    required property string secret
    readonly property alias text: textInput.text
    readonly property alias input: textInput
    readonly property real gapShare: 1.08
    readonly property real step: dot * (1 + gapShare)
    readonly property real checkingAlpha: 0.5
    readonly property real shadeShare: 0.6
    readonly property real dropShare: 0.12

    signal entered(string secret)
    signal edited(string secret)

    function followSecret(): void {
        if (textInput.text !== secret)
            textInput.text = secret
    }
    function take(): void { textInput.forceActiveFocus() }
    function takeTyped(text: string): void {
        take()
        if (textInput.readOnly)
            return
        textInput.insert(textInput.cursorPosition, text)
    }

    onSecretChanged: followSecret()
    Component.onCompleted: followSecret()

    implicitWidth: dot
    implicitHeight: dot * 2

    TypedDots {
        id: typed
        input: textInput
    }

    Spring {
        id: middle
        feel: Feels.glide
        target: Math.max(0, (typed.count - 1) / 2)
    }

    TextInput {
        id: textInput
        anchors.fill: parent
        opacity: 0
        focus: true
        echoMode: TextInput.Password
        readOnly: field.checking || field.closed
        onAccepted: if (text !== "") field.entered(text)
        onTextChanged: {
            typed.match()
            if (text !== field.secret)
                field.edited(text)
        }
    }

    Lift {
        anchors.centerIn: parent
        width: field.width
        height: field.dot
        sigma: field.dot * field.shadeShare
        drop: field.dot * field.dropShare

        Item {
            width: field.width
            height: field.dot

            Repeater {
                model: typed
                delegate: TypedDot {
                    required property int index
                    x: field.width / 2 - field.dot / 2 + (index - middle.value) * field.step
                    size: field.dot
                    color: field.checking ? Theme.alpha("white", field.checkingAlpha) : "white"
                    Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
                }
            }
        }
    }
}
