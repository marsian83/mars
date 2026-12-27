pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: barPlaces

    required property var places
    required property string shape
    required property bool solid
    required property Component piece
    property bool blurred: false
    property Item backdrop: null
    property rect backdropArea
    readonly property alias layout: barLayout
    readonly property real room: Tokens.barHeight + barLayout.faces.roomAbove
    default property alias beneath: underPieces.data

    implicitHeight: room

    function seenOf(left: real, top: real, across: real, down: real): rect {
        const scaleAcross = backdropArea.width / Math.max(1, width)
        const scaleDown = backdropArea.height / Math.max(1, height)
        return Qt.rect(backdropArea.x + left * scaleAcross, backdropArea.y + top * scaleDown,
                       across * scaleAcross, down * scaleDown)
    }

    Item {
        id: band
        y: barLayout.faces.top
        width: barPlaces.width
        height: Tokens.barHeight

        Repeater {
            model: barLayout.faces
            delegate: BarGround {
                id: face
                ground: barLayout.faces.ground
                blurred: barPlaces.blurred
                behind: barPlaces.backdrop
                look: Tokens.panelGlass
                seen: barPlaces.seenOf(face.shownX + face.boxX, band.y + face.faceY, face.boxWidth, face.faceHeight)
            }
        }

        Item {
            id: underPieces
            anchors.fill: parent
        }

        BarLayout {
            id: barLayout
            anchors.fill: parent
            places: barPlaces.places
            spacing: Tokens.controlGap
            side: Tokens.barSide
            islandHeight: Tokens.barIslandHeight
            fillHeight: Tokens.barModuleHeight
            feel: Feels.glide
            landFeel: Feels.arrive
            faces.shape: barPlaces.shape
            faces.solid: barPlaces.solid
            faces.glass: Tokens.glassAlpha
            faces.inset: Tokens.hyprGapsOut
            faces.corner: Tokens.barCorner
            onKeysChanged: order.follow(keys)
            Component.onCompleted: order.follow(keys)

            KeyOrder { id: order }

            Repeater {
                model: order
                delegate: barPlaces.piece
                onItemAdded: (index, item) => barLayout.adopt(order.get(index).key, item)
            }
        }
    }
}
