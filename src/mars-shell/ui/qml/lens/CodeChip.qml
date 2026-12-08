pragma ComponentBehavior: Bound
import QtQuick

PlacedPill {
    id: chip

    required property var code
    readonly property int leadPad: 14
    readonly property int inset: 4

    Glass {
        pill: true
        packed: true
        blurred: false
        ground: 1
        inset: chip.inset
        CodeRow {
            lens: chip.lens
            code: chip.code
            leftPadding: chip.leadPad - chip.inset
        }
    }
}
