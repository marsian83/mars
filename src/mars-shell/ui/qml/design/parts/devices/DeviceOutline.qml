pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: outline

    property var screen: null
    property var face: null
    property string label
    property bool mark: false
    readonly property real aspect: screen && screen.width > 0 && screen.height > 0 ? screen.width / screen.height : Tokens.deviceAspect
    readonly property var shape: screen ? screen.shape ?? null : null
    readonly property real shorter: Math.min(body.width, body.height)
    readonly property real fallbackCorner: Math.max(Tokens.small, Math.round(shorter * Tokens.deviceCornerShare))
    readonly property var corners: mark ? [Tokens.deviceMarkCorner, Tokens.deviceMarkCorner, Tokens.deviceMarkCorner, Tokens.deviceMarkCorner]
                                        : shape && shape.corners ? shape.corners.map(share => share * shorter)
                                                                 : [fallbackCorner, fallbackCorner, fallbackCorner, fallbackCorner]
    readonly property real corner: Math.max(...corners)
    readonly property var cutouts: shape && !mark ? shape.cutouts ?? [] : []
    readonly property var folds: shape && !mark ? shape.folds ?? [] : []
    readonly property list<string> colours: face && !mark ? face.colours ?? [] : []
    readonly property bool painted: colours.length > 0
    readonly property rect drawn: Qt.rect(body.x, body.y, body.width, body.height)

    Item {
        id: body
        anchors.centerIn: parent
        width: Math.round(Math.min(outline.width, outline.height * outline.aspect))
        height: Math.round(Math.min(outline.height, outline.width / outline.aspect))

        RoundedBox {
            anchors.fill: parent
            visible: !outline.mark && !outline.painted
            topLeftRadius: outline.corners[0]
            topRightRadius: outline.corners[1]
            bottomRightRadius: outline.corners[2]
            bottomLeftRadius: outline.corners[3]
            color: Theme.bgAlt
        }

        ShaderEffect {
            anchors.fill: parent
            visible: outline.painted
            property size size: Qt.size(width, height)
            property vector4d corners: Qt.vector4d(outline.corners[0], outline.corners[1], outline.corners[2], outline.corners[3])
            property color base: outline.colours[0] ?? "transparent"
            property color second: outline.colours[1] ?? base
            property color third: outline.colours[2] ?? second
            fragmentShader: "qrc:/shaders/aurora.frag.qsb"
        }

        RoundedBox {
            anchors.fill: parent
            topLeftRadius: outline.corners[0]
            topRightRadius: outline.corners[1]
            bottomRightRadius: outline.corners[2]
            bottomLeftRadius: outline.corners[3]
            color: "transparent"
            border.width: outline.mark ? Tokens.deviceMarkLine : Tokens.deviceEdge
            border.color: Theme.alpha(Theme.fg, outline.mark ? Tokens.deviceMarkAlpha : Tokens.hairlineAlpha)
        }

        Repeater {
            model: outline.folds
            Rectangle {
                required property var modelData
                readonly property bool upright: modelData.line === "vertical"
                x: upright ? Math.round((modelData.x + modelData.w / 2) * body.width - width / 2) : 0
                y: upright ? 0 : Math.round((modelData.y + modelData.h / 2) * body.height - height / 2)
                width: upright ? Tokens.deviceEdge : body.width
                height: upright ? body.height : Tokens.deviceEdge
                color: Theme.alpha(Theme.fg, modelData.state === "half_opened" ? Tokens.foldBentAlpha : Tokens.hairlineAlpha)
            }
        }

        Repeater {
            model: outline.cutouts
            RoundedBox {
                required property var modelData
                readonly property real centreX: (modelData.x + modelData.w / 2) * body.width
                readonly property real centreY: (modelData.y + modelData.h / 2) * body.height
                width: Math.max(Tokens.deviceHoleLeast, modelData.w * body.width)
                height: Math.max(Tokens.deviceHoleLeast, modelData.h * body.height)
                x: centreX - width / 2
                y: centreY - height / 2
                radius: Math.min(width, height) / 2
                color: Qt.rgba(0, 0, 0, Tokens.deviceHoleAlpha)
            }
        }

        Scrim {
            visible: outline.painted && label.visible
            width: body.width
            height: label.height + 3 * Tokens.deviceLabelPad
            anchors.bottom: parent.bottom
            fromBottom: true
            strength: Tokens.pictureLabelAlpha
            radius: 0
            bottomLeftRadius: outline.corners[3]
            bottomRightRadius: outline.corners[2]
        }

        StageLabel {
            id: label
            visible: outline.label !== "" && body.width >= Tokens.tileNameLeast
            x: Tokens.deviceLabelPad
            y: body.height - height - Tokens.deviceLabelPad
            width: body.width - 2 * Tokens.deviceLabelPad
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            role: "caption"
            color: outline.painted ? Qt.rgba(1, 1, 1, inkAlpha) : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            font.weight: Font.Medium
            renderType: Text.QtRendering
            text: outline.label
        }
    }
}
