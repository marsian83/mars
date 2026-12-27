pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: scene
    width: 400
    height: 400
    property list<string> titles: ["First", "Second", "Wanted", "Last"]
    property bool arrived: true
    property alias page: settingsPage
    readonly property Item flash: flashOf(settingsPage)

    function flashOf(item: Item): Item {
        for (let at = 0; at < item.children.length; ++at) {
            const found = item.children[at] as RowFlash ?? flashOf(item.children[at])
            if (found)
                return found
        }
        return null
    }

    Item {
        objectName: "elsewhere"
        width: 10
        height: 10
        activeFocusOnTab: true
    }
    SettingsPage {
        id: settingsPage
        anchors.fill: parent
        visible: false
        aside: Header { text: "Beside" }
        Repeater {
            model: scene.titles
            SettingsRow {
                required property string modelData
                title: modelData
                visible: scene.arrived || modelData === "First"
            }
        }
        Header { text: "Heading" }
        SettingsRow { title: "Under heading" }
    }
}
