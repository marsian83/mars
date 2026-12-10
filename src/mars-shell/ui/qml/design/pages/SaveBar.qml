pragma ComponentBehavior: Bound
import QtQuick

Appear {
    id: bar

    property bool busy: false
    signal saved()
    signal cancelled()

    origin: Qt.point(0.5, 1)
    lift: Tokens.saveBarLift

    Glass {
        blurred: false
        Concentric.minimum: Tokens.control
        corner: Concentric.largest
        defaultCorner: Concentric.defaultLargest
        ground: 1
        padded: true
        Row {
            spacing: Tokens.controlGap
            Spinner {
                anchors.verticalCenter: parent.verticalCenter
                visible: bar.busy
                spinning: bar.busy
            }
            Button {
                rounded: true
                filled: true
                text: "Cancel"
                enabled: !bar.busy
                onClicked: bar.cancelled()
            }
            Button {
                kind: "primary"
                rounded: true
                text: "Save"
                enabled: !bar.busy
                onClicked: bar.saved()
            }
        }
    }
}
