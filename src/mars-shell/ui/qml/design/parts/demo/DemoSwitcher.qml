pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: switcher

    required property string style
    required property list<string> apps
    required property int picked
    required property size windowSize

    readonly property int count: apps.length
    readonly property real gap: 5
    readonly property real boardEdge: 4
    readonly property real iconSize: 15
    readonly property real iconCorner: 4
    readonly property real iconPitch: 22
    readonly property real slabEdge: 5
    readonly property real dockPictureShare: 0.9
    readonly property point middle: Qt.point(width / 2, height * 0.52)
    readonly property size radii: Qt.size(width * 0.385, height * 0.32)
    readonly property real centreShare: 0.86
    readonly property real moonShare: 0.36
    readonly property real quarter: Math.PI / 2
    readonly property bool turns: !Tokens.reducedMotion
    readonly property real apart: 2 * Math.PI / Math.max(1, turns ? count - 1 : count)
    readonly property size tile: Qt.size((width * 0.9 - gap) / count - gap, (width * 0.9 - gap) / count - 3 * gap)

    function tone(app: string): color {
        return app === "browser" ? Theme.accent : app === "chat" ? Theme.teal : app === "terminal" ? Theme.green : Theme.purple
    }

    component Board: SketchSurface {
        color: Theme.mix(Theme.bg, Theme.fg, Tokens.selected)
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.alpha(Theme.bg, switcher.style === "orbit" ? Tokens.switcherOrbitShade : Tokens.switcherShade)
    }
    Loader {
        anchors.fill: parent
        sourceComponent: switcher.style === "orbit" ? orbit : switcher.style === "pictures" ? pictures : dock
    }

    Component {
        id: dock
        Item {
            Board {
                id: slab
                anchors.horizontalCenter: parent.horizontalCenter
                y: parent.height - height - switcher.slabEdge
                width: switcher.count * switcher.iconPitch + 2 * switcher.gap
                height: switcher.iconSize + 2 * switcher.gap
            }
            Repeater {
                model: switcher.apps
                SketchLine {
                    id: icon
                    required property string modelData
                    required property int index
                    readonly property bool current: index === switcher.picked
                    x: slab.x + switcher.gap + (index + 0.5) * switcher.iconPitch - width / 2
                    y: slab.y + switcher.gap
                    length: switcher.iconSize
                    thick: switcher.iconSize
                    radius: switcher.iconCorner
                    color: switcher.tone(modelData)
                    opacity: lit.value
                    scale: swell.value
                    transformOrigin: Item.Bottom
                    Spring { id: swell; feel: Feels.fit; target: icon.current ? Tokens.switcherPickedScale : 1 }
                    Spring { id: lit; feel: Feels.fade; target: icon.current ? 1 : Tokens.switcherWaitingAlpha }
                }
            }
            Repeater {
                model: switcher.apps
                Fade {
                    id: page
                    required property string modelData
                    required property int index
                    current: index === switcher.picked
                    width: switcher.windowSize.width * switcher.dockPictureShare
                    height: switcher.windowSize.height * switcher.dockPictureShare
                    anchors.horizontalCenter: parent?.horizontalCenter
                    y: slab.y - height - 2 * switcher.gap
                    Board {
                        anchors.fill: parent
                        anchors.margins: -switcher.boardEdge
                    }
                    DemoPicture {
                        anchors.fill: parent
                        app: page.modelData
                        windowSize: switcher.windowSize
                    }
                }
            }
        }
    }

    Component {
        id: orbit
        Item {
            OrbitRing {
                x: switcher.middle.x - width / 2
                y: switcher.middle.y - height / 2
                width: 2 * switcher.radii.width
                height: 2 * switcher.radii.height
                thickness: 1
            }
            Repeater {
                model: switcher.apps
                DemoPicture {
                    id: moon
                    required property string modelData
                    required property int index
                    readonly property int stepsAhead: (index - switcher.picked + switcher.count) % switcher.count
                    readonly property bool current: stepsAhead === 0
                    readonly property real turned: !switcher.turns ? switcher.quarter - switcher.apart * (index + 0.5) : current ? switcher.quarter : switcher.quarter - switcher.apart * (stepsAhead - 0.5)
                    readonly property real share: switcher.centreShare + (switcher.moonShare * (1 + Tokens.switcherOrbitDepth * Math.sin(angle.value)) - switcher.centreShare) * away.value

                    function turn(): void {
                        const whole = 2 * Math.PI
                        angle.target = turned + whole * Math.round((angle.target - turned) / whole)
                        away.target = current ? 0 : 1
                    }

                    app: modelData
                    windowSize: switcher.windowSize
                    width: windowSize.width * share
                    height: windowSize.height * share
                    x: switcher.middle.x + Math.cos(angle.value) * away.value * switcher.radii.width - width / 2
                    y: switcher.middle.y + Math.sin(angle.value) * away.value * switcher.radii.height - height / 2
                    z: current ? 1 : 0
                    onTurnedChanged: turn()
                    Component.onCompleted: {
                        angle.jump(turned)
                        away.jump(current ? 0 : 1)
                    }
                    Spring { id: angle; feel: Feels.fit }
                    Spring { id: away; feel: Feels.fit }
                }
            }
        }
    }

    Component {
        id: pictures
        Item {
            Board {
                id: panel
                anchors.centerIn: parent
                width: switcher.count * (switcher.tile.width + switcher.gap) + switcher.gap
                height: switcher.tile.height + 2 * switcher.gap
            }
            Repeater {
                model: switcher.apps
                Tint {
                    id: place
                    required property string modelData
                    required property int index
                    readonly property bool current: index === switcher.picked
                    x: panel.x + switcher.gap + index * (switcher.tile.width + switcher.gap)
                    y: panel.y + switcher.gap
                    width: switcher.tile.width
                    height: switcher.tile.height
                    radius: Tokens.small
                    firm: current ? Tokens.selected : 0
                    border.width: current ? 1 : 0
                    border.color: Theme.accent
                    DemoPicture {
                        anchors.centerIn: parent
                        width: parent.width - 2 * switcher.gap
                        height: width * switcher.windowSize.height / switcher.windowSize.width
                        corner: 3
                        app: place.modelData
                        windowSize: switcher.windowSize
                    }
                }
            }
        }
    }
}
