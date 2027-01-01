import QtQuick

Item {
    id: scene
    width: 400
    height: 600

    property int dismissed: 0
    property int dismissedBeside: 0
    property bool besideShown: false
    property var note: null

    Column {
        width: 360
        Item {
            objectName: "above"
            width: parent.width
            height: 0
        }
        Loader {
            active: scene.besideShown
            visible: active
            width: parent.width
            sourceComponent: NoteCard {
                note: scene.note
                onDismiss: scene.dismissedBeside += 1
            }
        }
        NoteCard {
            objectName: "card"
            note: scene.note
            onDismiss: scene.dismissed += 1
        }
    }
}
