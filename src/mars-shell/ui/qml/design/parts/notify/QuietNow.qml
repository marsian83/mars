pragma ComponentBehavior: Bound
import QtQuick

Grow {
    id: now

    required property QuietTold told
    property bool roomy: false
    property string why
    property string waitingWords
    signal liftAsked()

    function follow(): void {
        if (!told.why)
            return
        why = told.why
        waitingWords = told.waitingWords
    }

    width: parent ? parent.width : implicitWidth
    open: told.why !== ""
    Component.onCompleted: follow()

    Connections {
        target: now.told
        function onWhyChanged() { now.follow() }
        function onWaitingWordsChanged() { now.follow() }
    }

    Group {
        width: now.width
        roomy: now.roomy
        SettingsRow {
            objectName: "notifications.quiet"
            size: "tall"
            title: now.why
            titleLines: 2
            sub: now.waitingWords
            subNum: true
            fitsTrail: true
            trail: Component {
                Button {
                    objectName: "notifications.lift"
                    filled: true
                    text: "Turn Off for Now"
                    onClicked: now.liftAsked()
                }
            }
        }
    }
}
