pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: bar
    property real value: 0
    property real thick: 5
    property int steps: 0
    property real mark: -1
    property real fillAlpha: 1
    property color color: Theme.fg
    property Flash lit: null
    implicitHeight: thick

    function pushedPastEnd(): void {
        if (!Tokens.reducedMotion)
            return
        if (lit)
            lit.again()
        else
            lit = lightMaker.createObject(bar) as Flash
    }

    readonly property real _gap: 4
    readonly property int _markWidth: 2
    readonly property int _markPastBar: 3
    readonly property int _markClear: 2
    readonly property int _n: Math.max(1, steps)
    readonly property real _seg: steps > 0 ? (width - _gap * (steps - 1)) / steps : width
    readonly property real _v: Math.min(1, Math.max(0, value))

    Component {
        id: lightMaker
        Flash {
            anchors.verticalCenter: parent.verticalCenter
            width: bar.width
            height: bar.thick
            radius: height / 2
            color: Theme.accent
            holdMs: 0
        }
    }

    Repeater {
        model: bar._n
        Item {
            id: seg
            required property int index
            readonly property real share: bar.steps > 0 ? Math.min(1, Math.max(0, bar._v * bar.steps - index)) : bar._v
            readonly property real fillW: bar._seg * share
            x: index * (bar._seg + bar._gap)
            width: bar._seg
            height: bar.thick
            y: (bar.height - bar.thick) / 2
            RoundedBox {
                width: Math.max(parent.width, bar.thick)
                height: parent.height
                radius: height / 2
                color: Theme.alpha(bar.color, Tokens.trackAlpha)
            }
            RoundedBox {
                visible: seg.fillW > 0
                width: Math.max(seg.fillW, bar.thick)
                height: parent.height
                radius: height / 2
                color: Theme.alpha(bar.color, (bar.steps > 0 ? 1 : bar.fillAlpha) * Math.min(1, seg.fillW / bar.thick))
            }
        }
    }

    Item {
        visible: bar.mark >= 0
        x: Math.round((bar.width - width) * Tokens.unit(bar.mark))
        y: (bar.height - height) / 2
        width: bar._markWidth
        height: bar.thick + 2 * bar._markPastBar
        Rectangle {
            anchors.centerIn: parent
            width: parent.width + 2 * bar._markClear
            height: bar.thick
            color: Theme.bg
        }
        RoundedBox {
            anchors.fill: parent
            radius: width / 2
            color: Theme.fg
        }
    }
}
