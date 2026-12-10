pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: glass

    property bool pill: false
    property bool packed: false
    property bool padded: false
    property bool blurred: true
    property real corner: Tokens.card
    property real defaultCorner: Tokens.defaultCard
    property real ground: Tokens.glassAlpha
    property real inset: padded ? Tokens.pad : 0
    readonly property real radius: pill ? shownHeight / 2 : Tokens.heldCorner(corner, defaultCorner, Math.min(shownWidth, shownHeight))
    readonly property int hairline: 1
    default property alias content: inner.data
    property alias backdrop: backdropHolder.data

    property bool fitsContent: false
    property point fitFeel: Tokens.springy(Feels.fit)
    property point holdAt: Qt.point(0, 0)
    property int roomsMoving: 0
    readonly property real shownWidth: fitsContent ? fitWidth.value : width
    readonly property real shownHeight: fitsContent ? fitHeight.value : height
    readonly property bool resizing: fitsContent && (fitWidth.running || fitHeight.running)
    readonly property alias face: cardFace
    readonly property real inPlacePx: 0.5
    readonly property real inPlaceSpeed: 30
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible
    signal settled()

    implicitWidth: inner.childrenRect.width + 2 * (inset + hairline)
    implicitHeight: inner.childrenRect.height + 2 * (inset + hairline)

    function settleSize(): void {
        fitWidth.jump(width)
        fitHeight.jump(height)
    }

    function closeEnough(spring: Spring): bool {
        return Math.abs(spring.value - spring.target) < inPlacePx && Math.abs(spring.speed) < inPlaceSpeed
    }

    function settleOnceClose(): void {
        if (!resizing || !closeEnough(fitWidth) || !closeEnough(fitHeight))
            return
        settleSize()
        settled()
    }

    function follow(spring: Spring, size: real): void {
        if (!fitsContent || !mapped)
            spring.jump(size)
        else if (roomsMoving === 0)
            spring.target = size
        else if (spring.running) {
            spring.value += size - spring.target
            spring.target = size
        } else
            spring.jump(size)
    }

    onWidthChanged: follow(fitWidth, width)
    onHeightChanged: follow(fitHeight, height)
    onFitsContentChanged: settleSize()
    Component.onCompleted: settleSize()

    Spring { id: fitWidth; feel: glass.fitFeel; onValueChanged: glass.settleOnceClose() }
    Spring { id: fitHeight; feel: glass.fitFeel; onValueChanged: glass.settleOnceClose() }

    Item {
        id: cardFace
        x: (glass.width - width) * glass.holdAt.x
        y: (glass.height - height) * glass.holdAt.y
        width: glass.shownWidth
        height: glass.shownHeight
        Concentric.radius: glass.radius
        Concentric.defaultRadius: glass.pill ? glass.radius : glass.defaultCorner

        Shadow {
            card: cardFace
            radius: glass.radius
            layers: glass.packed ? Tokens.shadowPacked : Tokens.shadow
            room: glass.packed ? Tokens.shadowPackedRoom : Tokens.shadowRoom
        }

        GlassFace {
            anchors.fill: parent
            radius: glass.radius
            defaultRadius: glass.pill ? glass.radius : glass.defaultCorner
            ground: glass.ground
            hairline: glass.hairline
            blurred: glass.blurred
        }

        Item {
            id: backdropHolder
            anchors.fill: parent
        }

        Item {
            id: view
            readonly property real edge: glass.hairline + glass.inset
            x: edge
            y: edge
            width: Math.max(0, cardFace.width - 2 * edge)
            height: Math.max(0, cardFace.height - 2 * edge)
            clip: glass.resizing

            Item {
                id: inner
                x: -cardFace.x
                y: -cardFace.y
                width: glass.width - 2 * view.edge
                height: glass.height - 2 * view.edge
            }
        }
    }
}
