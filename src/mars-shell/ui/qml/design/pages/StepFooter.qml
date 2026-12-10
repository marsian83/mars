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
    property bool nextShown: true
    property bool nextEnabled: true
    property string nextTone: ""
    property alias leading: leadingRow.data
    property alias extras: extrasRow.data
    readonly property alias nextButton: next
    readonly property alias backButton: back
    readonly property real dotsRoom: 2 * Math.max(0, Math.min(width / 2 - leadingRow.x - leadingRow.width - Tokens.gap,
                                                             actions.x - width / 2 - Tokens.gap))
    signal steppedBack()
    signal continued()
    signal picked(int index)

    width: parent ? parent.width : implicitWidth
    implicitHeight: Tokens.stepFooterHeight

    Hairline {
        width: footer.width
        visible: footer.lined
    }

    Row {
        id: leadingRow
        x: footer.inset
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.gap
    }

    PageDots {
        anchors.centerIn: parent
        visible: footer.dotted
        count: footer.count
        current: footer.current
        slotWidth: footer.count > 0 ? Math.max(Tokens.pageDotLeastSlot, Math.min(Tokens.pageDotSlot, footer.dotsRoom / footer.count))
                                    : Tokens.pageDotSlot
        onPicked: index => footer.picked(index)
    }

    Row {
        id: actions
        anchors.right: parent.right
        anchors.rightMargin: footer.inset
        anchors.verticalCenter: parent.verticalCenter
        spacing: Tokens.gap

        Row {
            id: extrasRow
            spacing: Tokens.gap
        }
        Button {
            id: back
            objectName: "step.back"
            visible: footer.backShown
            text: footer.backText
            onClicked: footer.steppedBack()
        }
        Button {
            id: next
            objectName: "step.next"
            visible: footer.nextShown
            enabled: footer.nextEnabled
            kind: footer.nextPrimary ? "primary" : "plain"
            filled: !footer.nextPrimary
            tone: footer.nextTone
            text: footer.nextText
            onClicked: footer.continued()
        }
    }
}
