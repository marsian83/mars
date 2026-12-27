pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: editor

    required property string path
    required property list<string> colours
    required property real startStrength
    required property string schemeName
    signal cancelled()
    signal used(real strength)

    property real strength: startStrength
    onStartStrengthChanged: strength = startStrength
    onPathChanged: {
        strength = startStrength
        if (path !== "")
            forceActiveFocus()
    }
    Keys.onEscapePressed: event => {
        event.accepted = editor.path !== ""
        editor.cancelled()
    }

    implicitHeight: column.implicitHeight

    Column {
        id: column
        width: editor.width
        spacing: Tokens.settingsCardPad
        RecolourCompare {
            width: parent.width
            height: implicitHeight
            source: Tokens.fileUrl(editor.path)
            colours: editor.colours
            strength: editor.strength
            before: "Original"
            after: editor.schemeName
        }
        Item {
            width: parent.width
            height: Math.max(strengthRow.height, buttons.height)
            Row {
                id: strengthRow
                spacing: Tokens.fieldGap
                anchors.verticalCenter: parent.verticalCenter
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "strong"
                    text: "Strength"
                }
                Slider {
                    anchors.verticalCenter: parent.verticalCenter
                    width: Tokens.strengthSlider
                    Accessible.name: "Strength"
                    value: editor.strength
                    step: 0.05
                    onMoved: value => editor.strength = value
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    num: true
                    role: "sub"
                    text: `${Math.round(editor.strength * 100)}%`
                }
            }
            Row {
                id: buttons
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: Tokens.controlGap
                Button {
                    filled: true
                    text: "Cancel"
                    onClicked: editor.cancelled()
                }
                Button {
                    kind: "primary"
                    text: "Use as wallpaper"
                    onClicked: editor.used(editor.strength)
                }
            }
        }
    }
}
