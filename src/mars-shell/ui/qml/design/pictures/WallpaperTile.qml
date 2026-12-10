pragma ComponentBehavior: Bound
import QtQuick

Nudge {
    id: tile

    property url source
    property list<string> colours: []
    property bool recolour: false
    property real strength: Tokens.recolourStrength
    property bool chosen: false
    property bool busy: false
    property string name
    property bool favourite: false
    property bool favourable: false
    signal picked()
    signal favourited(bool on)

    readonly property bool ready: picture.status === Image.Ready
    readonly property bool lost: picture.status === Image.Error
    readonly property real labelAbove: 14
    readonly property real labelPad: 8
    readonly property real labelBelow: 5

    pressed: tap.pressed
    activeFocusOnTab: true
    Keys.onPressed: event => {
        if (ListKeys.activates(event)) {
            event.accepted = true
            tile.picked()
        }
    }

    Shimmer {
        width: tile.width
        height: tile.height
        visible: !tile.ready
    }
    RecolouredPicture {
        id: picture
        width: tile.width
        height: tile.height
        source: tile.source
        load: tile.source.toString() !== ""
        colours: tile.colours
        recolour: tile.recolour
        strength: tile.strength
        bare: true
        opacity: arrival.value
    }
    Spring {
        id: arrival
        feel: Feels.fade
        target: tile.ready ? 1 : 0
    }
    Item {
        width: tile.width
        height: tile.height
        clip: true
        opacity: hover.hovered || tile.activeFocus ? 1 : 0
        visible: opacity > 0 && tile.name !== ""
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
        RoundedBox {
            width: tile.width
            height: name.implicitHeight + tile.labelAbove + tile.labelBelow
            anchors.bottom: parent.bottom
            bottomLeftRadius: picture.radius
            bottomRightRadius: picture.radius
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0) }
                GradientStop { position: 1; color: Qt.rgba(0, 0, 0, Tokens.pictureLabelAlpha) }
            }
            StageLabel {
                id: name
                x: tile.labelPad
                y: tile.labelAbove
                width: parent.width - 2 * tile.labelPad
                elide: Text.ElideRight
                size: Tokens.caption
                text: tile.name
            }
        }
    }
    RoundedBox {
        anchors.centerIn: parent
        visible: waiting.shown
        width: Tokens.iconButton
        height: width
        radius: width / 2
        color: Theme.alpha(Theme.bg, Tokens.stickyAlpha)
        Spinner {
            anchors.centerIn: parent
            spinning: waiting.shown
        }
    }
    ChosenRing {
        chosen: tile.chosen
    }

    Item {
        id: heart
        readonly property real inset: 6
        x: tile.width - width - inset
        y: inset
        width: Tokens.iconButton
        height: Tokens.iconButton
        visible: tile.favourable && (tile.favourite || hover.hovered)
        RoundedBox {
            anchors.fill: parent
            radius: width / 2
            color: Qt.rgba(0, 0, 0, Tokens.pictureLabelAlpha)
        }
        InkGlyph {
            anchors.fill: parent
            size: Tokens.body
            color: tile.favourite ? Theme.red : "white"
            text: tile.favourite ? Tokens.glyphHeart : Tokens.glyphHeartOutline
            scale: beat.value
        }
        Spring { id: beat; feel: Feels.pop; target: 1 }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: {
                beat.jump(Tokens.heartPopFrom)
                beat.target = 1
                tile.favourited(!tile.favourite)
            }
        }
    }

    Pending { id: waiting; active: tile.busy }
    HoverHandler { id: hover; parent: tile.hits; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; parent: tile.hits; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tile.picked() }
}
