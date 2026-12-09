pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: footer

    property int count: 0
    property int current: 0
    property bool dotted: count > 1
    property bool lined: true
    property real inset: Tokens.cardPad
    property string backText: "Back"
    property bool backShown: current > 0
    property string nextText: "Continue"
    property bool nextPrimary: true
    signal steppedBack()
    signal continued()
    signal picked(int index)

    width: parent ? parent.width : implicitWidth
    implicitHeight: Tokens.stepFooterHeight

    Hairline {
        width: footer.width
        visible: footer.lined
    }

    PageDots {
        anchors.centerIn: parent
        visible: footer.dotted
        count: footer.count
        current: footer.current
        onPicked: index => footer.picked(index)
    }

    Row {
        anchors.right: parent.right
        anchors.rightMargin: footer.inset
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.gap

        Button {
            objectName: "step.back"
            visible: footer.backShown
            text: footer.backText
            onClicked: footer.steppedBack()
        }
        Button {
            objectName: "step.next"
            kind: footer.nextPrimary ? "primary" : "plain"
            filled: !footer.nextPrimary
            text: footer.nextText
            onClicked: footer.continued()
        }
    }
}
