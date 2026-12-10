pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hop

    property real rise: 12
    property point feel: Feels.pop
    default property alias content: holder.data
    readonly property real lifted: Math.max(0, up.value)

    implicitWidth: holder.childrenRect.width
    implicitHeight: holder.childrenRect.height

    function kickFor(peak: real): real {
        const swing = 2 * Math.PI / feel.x
        const damping = Math.min(feel.y, Tokens.hopDampingMost)
        const carried = Math.sqrt(1 - damping * damping)
        return peak * swing * Math.exp(damping / carried * Math.atan(carried / damping))
    }

    function play(): void {
        if (Tokens.reducedMotion)
            return
        up.jump(lifted)
        up.speed = kickFor(rise)
    }

    Spring { id: up; feel: hop.feel; target: 0 }

    Item {
        id: holder
        width: hop.width
        height: hop.height
        transform: Translate { y: -hop.lifted }
    }
}
