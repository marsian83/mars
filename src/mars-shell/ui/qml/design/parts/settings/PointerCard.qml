pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: card

    required property string name
    property string author
    property string sourceName
    property var colours: []
    property var pictures: ({})
    property bool custom: false
    property bool chosen: false
    property string chosenColour
    property bool busy: false
    signal picked()
    signal colourPicked(string id)
    signal opened()
    signal lost()
    signal loaded()

    readonly property list<string> shapes: ["arrow", "hand", "text"]
    readonly property real picture: 36
    readonly property real padTop: 12
    readonly property real padBottom: 8
    readonly property real pictureGap: 10
    readonly property real nameGap: 8

    function allDrawn(): bool {
        for (let i = 0; i < drawnShapes.count; ++i) {
            const status = (drawnShapes.itemAt(i) as Image).status
            if (status === Image.Loading || status === Image.Error)
                return false
        }
        return true
    }

    spacing: Tokens.fieldGap

    ChoiceCard {
        id: face
        width: card.width
        height: card.padTop + card.picture + card.nameGap + nameText.implicitHeight + byLine.height + card.padBottom
        nameLine: nameText
        chosen: card.chosen
        busy: card.busy
        onPicked: card.picked()
        Accessible.role: Accessible.RadioButton
        Accessible.name: card.name
        Accessible.checked: card.chosen
        Accessible.checkable: true
        Accessible.onPressAction: if (face.enabled) card.picked()
        TipHover { parent: face.hits; text: nameText.truncated ? card.name : "" }

        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            y: card.padTop
            spacing: card.pictureGap
            Repeater {
                id: drawnShapes
                model: card.shapes
                Image {
                    id: image
                    required property string modelData
                    width: card.picture
                    height: card.picture
                    source: Tokens.fileUrl(card.pictures[image.modelData])
                    sourceSize.width: card.picture
                    sourceSize.height: card.picture
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    opacity: arrival.value
                    onStatusChanged: {
                        if (image.status === Image.Error)
                            card.lost()
                        else if (image.status === Image.Ready && card.allDrawn())
                            card.loaded()
                    }
                    Spring {
                        id: arrival
                        feel: Feels.fade
                        target: image.status === Image.Ready ? 1 : 0
                    }
                }
            }
        }
        Txt {
            id: nameText
            x: face.padX
            y: card.padTop + card.picture + card.nameGap
            width: face.nameEnd - x
            role: "strong"
            elide: Text.ElideRight
            text: card.name
        }
        Item {
            id: byLine
            x: face.padX
            y: nameText.y + nameText.height
            width: parent.width - face.padX - Tokens.controlGap
            height: Math.max(byText.implicitHeight, link.implicitHeight)
            Txt {
                id: byText
                width: link.visible ? link.x - Tokens.controlGap : parent.width
                height: parent.height
                role: "sub"
                elide: Text.ElideRight
                text: card.sourceName || `by ${card.author}`
            }
            Button {
                id: link
                visible: card.sourceName === ""
                x: parent.width - width
                kind: "icon"
                glyph: Tokens.glyphGitHub
                tip: "Open on GitHub"
                onClicked: card.opened()
            }
        }
    }

    Txt {
        visible: !card.chosen && card.colours.length > 0
        width: card.width
        height: Tokens.swatch
        verticalAlignment: Text.AlignVCenter
        role: "sub"
        text: card.colours.length === 1 ? "1 colour" : `${card.colours.length} colours`
    }
    Flow {
        visible: card.chosen && card.colours.length > 0
        width: card.width
        spacing: Tokens.controlGap
        Repeater {
            model: card.colours
            Swatch {
                required property var modelData
                colour: modelData.dot[0]
                outline: modelData.dot[1]
                tip: modelData.name
                chosen: card.chosen && card.chosenColour === modelData.id
                onPicked: card.colourPicked(modelData.id)
            }
        }
        Swatch {
            visible: card.custom
            text: "Custom"
            chosen: card.chosen && card.chosenColour === "custom"
            onPicked: card.colourPicked("custom")
        }
    }
}
