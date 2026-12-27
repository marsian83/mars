pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: grow

    property bool open: true
    property point feel: Feels.glide
    default property alias content: holder.data
    readonly property real natural: open ? holder.childrenRect.height : 0
    readonly property bool folded: !open && implicitHeight === 0
    property real lastRoom: 0
    readonly property bool mapped: visible && Window.window !== null && Window.window.visible

    implicitWidth: holder.childrenRect.width
    implicitHeight: Tokens.reducedMotion && Math.round(h.value) > 0 ? lastRoom : Math.max(0, Math.round(h.value))
    clip: !open || h.running

    onNaturalChanged: {
        const fades = natural === 0 || h.target === 0 || h.running
        if (natural > 0)
            lastRoom = natural
        if (mapped && (fades || !Tokens.reducedMotion))
            h.target = natural
        else
            h.jump(natural)
    }
    Component.onCompleted: h.jump(natural)

    function settle(): void { h.jump(h.target) }

    Spring { id: h; feel: Tokens.reducedMotion ? Feels.fade : grow.feel }
    property CardFollows follows: CardFollows { item: grow; moving: h.running }

    Item {
        id: holder
        width: grow.width
        height: grow.natural
        opacity: Tokens.reducedMotion && grow.lastRoom > 0 ? Tokens.unit(h.value / grow.lastRoom) : 1
        enabled: grow.open
    }
}
