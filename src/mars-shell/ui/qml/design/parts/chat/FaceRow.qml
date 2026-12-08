pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: faces

    property var people: []
    readonly property int atMost: 3
    readonly property int face: 20

    spacing: 3

    Repeater {
        model: faces.people.slice(0, faces.atMost)
        Avatar {
            required property var modelData
            size: faces.face
            name: modelData.name ?? ""
            picture: modelData.picture ?? ""
        }
    }
}
