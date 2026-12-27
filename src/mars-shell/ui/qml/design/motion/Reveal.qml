pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: reveal

    property bool open: false
    property bool slideRight: true
    property bool keepRoom: true
    property bool vertical: false
    property bool clips: true
    default property alias content: holder.data
    readonly property bool revealed: open && share >= 1
    property real share: open ? 1 : 0

    function roomOf(natural: real): real {
        return Math.round(natural * (Tokens.reducedMotion ? Math.ceil(share) : share))
    }

    Behavior on share {
        NumberAnimation { id: sliding; duration: Tokens.slideMs; easing.type: Easing.OutCubic }
    }
    property CardFollows follows: CardFollows { item: reveal; moving: sliding.running }

    readonly property real childWidth: holder.childrenRect.width
    readonly property real childHeight: holder.childrenRect.height
    implicitWidth: vertical ? childWidth : roomOf(childWidth)
    implicitHeight: vertical ? roomOf(childHeight) : childHeight
    width: implicitWidth
    height: implicitHeight
    visible: keepRoom || open || share > 0
    clip: clips && share < 1

    Item {
        id: holder
        x: !reveal.vertical && reveal.slideRight ? reveal.width - reveal.childWidth : 0
        y: reveal.vertical ? reveal.height - reveal.childHeight : 0
        width: reveal.childWidth
        height: reveal.vertical ? reveal.childHeight : parent.height
        opacity: Tokens.reducedMotion ? reveal.share : 1
    }
}
