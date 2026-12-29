import QtQuick

Item {
    id: scene
    width: 400
    height: 600

    property int dismissed: 0
    property var note: null

    Column {
        width: 360
        Item {
            objectName: "above"
            width: parent.width
            height: 0
        }
        NoteCard {
            objectName: "card"
            note: scene.note
            onDismiss: scene.dismissed += 1
        }
    }
}
