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
    property bool removable: false
    property bool tunable: false
    property bool savable: false
    property bool saving: false
    property bool saved: false
    signal picked()
    signal favourited(bool on)
    signal saveAsked()
    signal removed()
    signal tuneAsked()

    readonly property bool ready: picture.status === Image.Ready
    readonly property bool lost: picture.status === Image.Error
    readonly property string keysWords: [
        tile.favourable && !tile.removable ? tile.favourite ? "F to unfavourite" : "F to favourite" : "",
        tile.savable && !tile.saved ? "S to save" : "",
        tile.removable ? "Delete to remove" : ""
    ].filter(words => words !== "").join(" · ")
    readonly property real labelAbove: 14
    readonly property real labelPad: 8
    readonly property real labelBelow: 5
    readonly property real markInset: 6
    readonly property bool pointed: hover.hovered || heart.hovered || saveMark.hovered || closeMark.hovered || tuneMark.hovered

    component CornerMark: Item {
        id: mark
        property string glyph
        property GlyphSwap swap: null
        property color tint: "white"
        property int place: 0
        property string tip
        readonly property bool hovered: tipHover.hovered
        signal tapped()
        x: tile.width - (width + tile.markInset) * (place + 1)
        y: tile.markInset
        width: Tokens.iconButton
        height: Tokens.iconButton
        RoundedBox {
            anchors.fill: parent
            radius: width / 2
            color: Qt.rgba(0, 0, 0, Tokens.pictureLabelAlpha)
        }
        SwapGlyph {
            anchors.centerIn: parent
            font.pixelSize: Tokens.body
            color: mark.tint
            glyph: mark.glyph
            swap: mark.swap
        }
        TipHover { id: tipHover; text: mark.tip }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: mark.tapped()
        }
    }

    pressed: tap.pressed
    activeFocusOnTab: true
    Accessible.role: Accessible.RadioButton
    Accessible.name: tile.name
    Accessible.description: tile.keysWords
    Accessible.checkable: true
    Accessible.checked: tile.chosen
    Accessible.onPressAction: tile.picked()
    Keys.onPressed: event => {
        const plain = event.modifiers === Qt.NoModifier && !event.isAutoRepeat
        if (ListKeys.activates(event)) {
            event.accepted = true
            tile.picked()
        } else if (event.key === Qt.Key_Delete && tile.removable) {
            event.accepted = true
            tile.removed()
        } else if (ListKeys.asksMenu(event) && tile.tunable) {
            event.accepted = true
            tile.tuneAsked()
        } else if (event.key === Qt.Key_F && plain && tile.favourable && !tile.removable) {
            event.accepted = true
            heart.tapped()
        } else if (event.key === Qt.Key_S && plain && tile.savable) {
            event.accepted = true
            saveMark.tapped()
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
        opacity: tile.pointed || tile.activeFocus ? 1 : 0
        visible: opacity > 0 && (tile.name !== "" || hint.visible)
        Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
        RoundedBox {
            width: tile.width
            height: words.implicitHeight + tile.labelAbove + tile.labelBelow
            anchors.bottom: parent.bottom
            bottomLeftRadius: picture.radius
            bottomRightRadius: picture.radius
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0) }
                GradientStop { position: 1; color: Qt.rgba(0, 0, 0, Tokens.pictureLabelAlpha) }
            }
            Column {
                id: words
                x: tile.labelPad
                y: tile.labelAbove
                width: parent.width - 2 * tile.labelPad
                StageLabel {
                    width: words.width
                    visible: text !== ""
                    size: Tokens.caption
                    text: tile.name
                }
                StageLabel {
                    id: hint
                    width: words.width
                    visible: tile.activeFocus && text !== ""
                    size: Tokens.caption
                    quiet: true
                    text: tile.keysWords
                }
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
        aimed: tile.activeFocus
    }

    CornerMark {
        id: heart
        visible: tile.favourable && !tile.removable && (tile.favourite || tile.pointed || tile.activeFocus)
        tint: tile.favourite ? Theme.red : "white"
        glyph: tile.favourite ? Tokens.glyphHeart : Tokens.glyphHeartOutline
        swap: GlyphSwap { among: [Tokens.glyphHeart, Tokens.glyphHeartOutline] }
        onTapped: tile.favourited(!tile.favourite)
    }
    CornerMark {
        id: saveMark
        visible: tile.savable && (tile.pointed || tile.activeFocus || tile.saving)
        place: tile.favourable && !tile.removable ? 1 : 0
        glyph: tile.saved ? Tokens.glyphCheck : Tokens.glyphDownloads
        swap: GlyphSwap {
            among: [Tokens.glyphDownloads, Tokens.glyphCheck]
            busy: savingShown.shown
        }
        tip: tile.saved ? "Saved to Downloads/wallpapers" : "Save to Downloads/wallpapers"
        onTapped: if (!tile.saving && !tile.saved) tile.saveAsked()
    }
    CornerMark {
        id: closeMark
        visible: tile.removable && (tile.pointed || tile.activeFocus)
        glyph: Tokens.glyphClose
        onTapped: tile.removed()
    }
    CornerMark {
        id: tuneMark
        visible: tile.tunable && (tile.pointed || tile.activeFocus)
        place: tile.removable ? 1 : 0
        glyph: Tokens.glyphTune
        tip: "Recolour strength"
        onTapped: tile.tuneAsked()
    }

    Pending { id: waiting; active: tile.busy }
    Pending { id: savingShown; active: tile.saving }
    HoverHandler { id: hover; parent: tile.hits; cursorShape: Qt.PointingHandCursor }
    TapHandler { id: tap; parent: tile.hits; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tile.picked() }
}
