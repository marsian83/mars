pragma ComponentBehavior: Bound
import QtQuick

Grid {
    id: buttons

    required property string cancelText
    required property string mainText
    required property bool mainEnabled
    required property bool cancelShown
    required property bool mainQuiet
    required property bool cancelLeads
    required property bool cancelTakesKeys
    required property bool dangerous
    readonly property real half: (width - spacing) / 2
    readonly property bool stacked: cancelShown && Math.max(cancel.naturalWidth, main.naturalWidth) > half
    readonly property real share: cancelShown && !stacked ? half : width

    signal dismissed()
    signal chosen()

    function focusForRequest(): void {
        if (cancelTakesKeys)
            cancel.forceActiveFocus()
        else
            cancel.focus = false
    }

    spacing: Tokens.authButtonGap
    columns: stacked ? 1 : 2

    Button {
        id: cancel
        objectName: "polkit.cancel"
        visible: buttons.cancelShown
        width: buttons.share
        most: buttons.width
        height: Math.max(Tokens.authButtonHeight, implicitHeight)
        kind: buttons.cancelLeads ? "primary" : "plain"
        filled: !buttons.cancelLeads
        text: buttons.cancelText
        onClicked: buttons.dismissed()
    }
    Button {
        id: main
        objectName: "polkit.authenticate"
        width: buttons.share
        most: buttons.width
        height: Math.max(Tokens.authButtonHeight, implicitHeight)
        kind: buttons.mainQuiet ? "plain" : "primary"
        filled: buttons.mainQuiet
        tone: buttons.dangerous ? "danger" : ""
        text: buttons.mainText
        enabled: buttons.mainEnabled
        onClicked: buttons.chosen()
    }
}
