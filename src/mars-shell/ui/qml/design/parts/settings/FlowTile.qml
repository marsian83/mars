pragma ComponentBehavior: Bound
import QtQuick

ShaderEffect {
    id: tile

    property bool running: false
    property string title
    property string sub
    readonly property real textInset: 14
    property real time: 0
    Concentric.minimum: Tokens.control
    property real radius: Concentric.largest
    property size size: Qt.size(width, height)
    property color accent: Theme.accent
    property color green: Theme.green
    property color bg: Theme.bg
    property Liquid carried: liquid
    readonly property real cycle: Tokens.flowCycleMs / 1000
    property real _began: 0

    fragmentShader: "qrc:/shaders/flow.frag.qsb"

    Liquid {
        id: liquid
        anchors.fill: parent
    }

    HoverHandler {
        id: hover
        enabled: tile.running && !Tokens.reducedMotion
        onHoveredChanged: {
            if (hovered)
                liquid.enter(point.position)
        }
        onPointChanged: {
            if (hovered)
                liquid.stir(point.position)
        }
    }

    PointHandler {
        enabled: hover.enabled
        onActiveChanged: {
            if (!active)
                return
            liquid.enter(point.position)
            liquid.push(point.position)
        }
        onPointChanged: {
            if (active)
                liquid.stir(point.position)
        }
    }

    Column {
        x: tile.textInset
        anchors.bottom: parent.bottom
        anchors.bottomMargin: tile.textInset
        width: tile.width - 2 * tile.textInset
        StageLabel {
            width: parent.width
            size: Tokens.heroText
            font.weight: Font.Bold
            text: tile.title
        }
        StageLabel {
            width: parent.width
            visible: text !== ""
            quiet: true
            size: Tokens.secondary
            text: tile.sub
        }
    }

    Timer {
        interval: Tokens.flowStepMs
        repeat: true
        running: tile.running && tile.OnScreen.decorates
        onRunningChanged: {
            if (running)
                tile._began = Clock.monotonic() - tile.time
        }
        onTriggered: tile.time = (Clock.monotonic() - tile._began) % tile.cycle
    }
}
