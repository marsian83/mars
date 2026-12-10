pragma ComponentBehavior: Bound
import QtQuick

FocusScope {
    id: line

    required property string title
    property string sub
    required property bool checked
    signal toggled(bool on)

    function flip(): void {
        toggle.flip(!toggle.shownOn)
    }

    implicitHeight: box.implicitHeight
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Space) {
            event.accepted = true
            line.flip()
        }
    }
    Accessible.role: Accessible.CheckBox
    Accessible.name: line.title
    Accessible.description: line.sub
    Accessible.checkable: true
    Accessible.checked: line.checked
    Accessible.onToggleAction: line.flip()
    Accessible.onPressAction: line.flip()

    Group {
        id: box
        width: line.width

        Item {
            width: parent.width
            implicitHeight: words.implicitHeight + 2 * Tokens.pad

            Column {
                id: words
                x: Tokens.rowPad
                y: Tokens.pad
                width: toggle.x - Tokens.gap - x
                Txt {
                    width: parent.width
                    role: "title"
                    text: line.title
                }
                Txt {
                    width: parent.width
                    visible: line.sub !== ""
                    role: "meta"
                    wrapMode: Text.Wrap
                    text: line.sub
                }
            }
            Switch {
                id: toggle
                x: parent.width - Tokens.rowPad - width
                anchors.verticalCenter: parent.verticalCenter
                checked: line.checked
                act: (on, done) => {
                    line.toggled(on)
                    done(true, null)
                }
            }
        }
    }
    FocusRing {
        visible: line.activeFocus
        around: box
        cornerRadius: box.radius
    }
}
