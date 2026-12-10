pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: sample

    required property Item behind
    required property string layout
    property var look: null

    readonly property real paneCorner: 2
    readonly property var drawings: ({
        tiling: {
            focused: 0,
            panes: [Qt.rect(0.04, 0.06, 0.44, 0.88), Qt.rect(0.52, 0.06, 0.44, 0.41), Qt.rect(0.52, 0.53, 0.44, 0.41)]
        },
        scrolling: {
            focused: 1,
            panes: [Qt.rect(-0.18, 0.06, 0.34, 0.88), Qt.rect(0.2, 0.06, 0.34, 0.88), Qt.rect(0.58, 0.06, 0.34, 0.88),
                Qt.rect(0.96, 0.06, 0.34, 0.88)]
        },
        floating: {
            focused: 2,
            panes: [Qt.rect(0.08, 0.1, 0.46, 0.52), Qt.rect(0.3, 0.38, 0.46, 0.52), Qt.rect(0.5, 0.16, 0.42, 0.46)]
        }
    })
    readonly property var drawing: sample.drawings[sample.layout] ?? sample.drawings.tiling

    Repeater {
        model: sample.drawing.panes
        GlassPane {
            id: pane
            required property rect modelData
            required property int index
            behind: sample.behind
            area: pane.modelData
            corner: sample.paneCorner
            look: sample.look
            focused: pane.index === sample.drawing.focused
        }
    }
}
