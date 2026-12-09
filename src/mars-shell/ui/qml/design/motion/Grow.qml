pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: grow

    property bool open: true
    property point feel: Feels.glide
    default property alias content: holder.data
    readonly property real natural: open ? holder.childrenRect.height : 0
    readonly property bool folded: !open && implicitHeight === 0
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    implicitWidth: holder.childrenRect.width
    implicitHeight: Math.max(0, Math.round(h.value))
    clip: !open || h.running

    onNaturalChanged: mapped ? h.target = natural : h.jump(natural)
    Component.onCompleted: h.jump(natural)

    function settle(): void { h.jump(h.target) }

    Spring { id: h; feel: grow.feel }
    property CardFollows follows: CardFollows { item: grow; moving: h.running }

    Item {
        id: holder
        width: grow.width
        height: grow.natural
        enabled: grow.open
    }
}
