pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: card

    property var groups: []
    property var yours: []
    property bool marked: true
    property string showing: ""
    signal takeBack(string key)

    readonly property var everyone: [].concat(...groups.map(([key, people]) => Array.from(people, person => ({ key: key, name: person.name, picture: person.picture }))))
    readonly property var listed: showing === "" ? everyone : everyone.filter(person => person.key === showing)
    readonly property int rowsInView: 6
    readonly property real rowRoom: Tokens.faceS + Tokens.rowPad

    width: Math.max(Tokens.messageInfoWidth, tabs.visible ? tabs.implicitWidth + 2 * padding : 0)
    padding: Tokens.menuPad
    spacing: Tokens.messageGap

    Segmented {
        id: tabs
        Accessible.name: "Reactions"
        visible: card.groups.length > 1
        choices: [{ key: "", name: `All ${card.everyone.length}` }]
            .concat(card.groups.map(([key, people]) => ({ key: key, name: `${key} ${people.length}` })))
        chosen: card.showing
        onPicked: key => card.showing = key
    }
    ScrollBox {
        width: card.width - 2 * card.padding
        maxHeight: card.rowsInView * card.rowRoom
        Repeater {
            model: card.listed
            delegate: ListRow {
                id: person
                required property var modelData
                readonly property bool mine: modelData.name === "You" && card.yours.includes(modelData.key)
                enabled: mine
                padX: Tokens.menuPad
                onClicked: card.takeBack(person.modelData.key)
                Avatar {
                    id: face
                    size: Tokens.faceS
                    name: person.modelData.name
                    picture: person.modelData.picture
                }
                Column {
                    anchors.left: face.right
                    anchors.leftMargin: Tokens.pad
                    anchors.right: mark.left
                    anchors.rightMargin: Tokens.pad
                    anchors.verticalCenter: face.verticalCenter
                    Txt {
                        width: parent.width
                        text: person.modelData.name
                        elide: Text.ElideRight
                    }
                    Txt {
                        visible: person.mine
                        role: "sub"
                        text: "Click to remove"
                    }
                }
                Txt {
                    id: mark
                    visible: card.marked
                    anchors.right: parent.right
                    anchors.verticalCenter: face.verticalCenter
                    text: card.marked ? person.modelData.key : ""
                }
            }
        }
    }
}
