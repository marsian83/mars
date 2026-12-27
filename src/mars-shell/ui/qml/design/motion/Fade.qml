pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: fade
    required property bool current
    property bool resizesCard: false
    readonly property bool cuts: resizesCard && Tokens.reducedMotion
    opacity: cuts ? Number(current) : alpha.value
    visible: opacity > 0
    enabled: current

    Spring {
        id: alpha
        feel: Feels.fade
        target: fade.current ? 1 : 0
    }
}
