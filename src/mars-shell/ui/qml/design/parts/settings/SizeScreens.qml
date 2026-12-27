pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: screens

    required property var wallpaper
    required property var sizes
    required property int chosen
    required property int best
    property int cursor: -1
    signal picked(int index)

    readonly property real screenHeight: Math.round(Tokens.sizeScreen / Tokens.wallpaperAspect)
    readonly property real largest: sizes.length > 0 ? sizes[0].scale : 1
    readonly property real windowLeft: 0.08
    readonly property real windowTop: 0.13
    readonly property real windowWidth: 0.84
    readonly property real windowHeight: 0.74
    readonly property real sideShare: 0.27
    readonly property real lineLeft: 0.36
    readonly property real lineThick: 4.8
    readonly property var lines: [[0.18, 0.38, true], [0.42, 0.52, false], [0.62, 0.44, false]]
    readonly property real labelGap: 6

    function named(index: int): string {
        if (index === best)
            return "Default"
        if (index === 0)
            return "Larger text"
        return index === sizes.length - 1 ? "More space" : ""
    }
    function spoken(index: int): string {
        return [named(index), `${sizes[index].width} × ${sizes[index].height}`].filter(words => words !== "").join(", ")
    }

    implicitHeight: row.implicitHeight
    activeFocusOnTab: true
    onActiveFocusChanged: cursor = activeFocus ? chosen : -1
    Accessible.role: Accessible.Grouping
    Accessible.name: RowAround.titleOf(screens)
    Keys.onPressed: event => {
        const step = event.key === Qt.Key_Right ? 1 : event.key === Qt.Key_Left ? -1 : 0
        if (step === 0 && !RowAround.activates(screens, event))
            return
        event.accepted = true
        if (step !== 0)
            cursor = Math.max(0, Math.min(sizes.length - 1, cursor + step))
        else if (cursor !== chosen)
            picked(cursor)
    }

    Row {
        id: row
        x: Math.max(0, (screens.width - implicitWidth) / 2)
        spacing: Tokens.sizeScreenGap
        Repeater {
            model: screens.sizes.length
            Column {
                id: choice
                required property int index
                readonly property real share: screens.sizes[index].scale / screens.largest
                spacing: screens.labelGap
                Item {
                    id: face
                    width: Tokens.sizeScreen
                    height: screens.screenHeight
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: screens.spoken(choice.index)
                    Accessible.checkable: true
                    Accessible.checked: choice.index === screens.chosen
                    Accessible.onPressAction: screens.picked(choice.index)
                    WallpaperPicture {
                        anchors.fill: parent
                        wallpaper: screens.wallpaper
                        radius: Tokens.small
                    }
                    RoundedBox {
                        anchors.fill: parent
                        radius: Tokens.small
                        color: Theme.alpha(Theme.bg, Tokens.tileDim)
                    }
                    SketchSurface {
                        x: Math.round(face.width * screens.windowLeft)
                        y: Math.round(face.height * screens.windowTop)
                        width: Math.round(face.width * screens.windowWidth * choice.share)
                        height: Math.round(face.height * screens.windowHeight * choice.share)
                        clip: true
                        Rectangle {
                            width: Math.round(parent.width * screens.sideShare)
                            height: parent.height
                            color: Theme.alpha(Theme.fg, Tokens.fill)
                        }
                        Repeater {
                            model: screens.lines
                            SketchLine {
                                required property var modelData
                                x: Math.round(parent.width * screens.lineLeft)
                                y: Math.round(parent.height * modelData[0])
                                length: Math.round(parent.width * modelData[1])
                                thick: Math.max(1, screens.lineThick * choice.share)
                                color: Theme.alpha(Theme.fg, modelData[2] ? 1 : Tokens.secondaryAlpha)
                            }
                        }
                    }
                    RingEdge {
                        anchors.fill: parent
                        radius: Tokens.small
                        color: Theme.alpha(Theme.fg, Tokens.divider)
                    }
                    ChosenRing {
                        corner: Tokens.small
                        chosen: choice.index === screens.chosen
                        hovered: hover.hovered
                        aimed: choice.index === screens.cursor
                    }
                    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                    TapHandler {
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: screens.picked(choice.index)
                    }
                }
                Txt {
                    width: Tokens.sizeScreen
                    horizontalAlignment: Text.AlignHCenter
                    role: "caption"
                    text: screens.named(choice.index)
                }
            }
        }
    }
}
