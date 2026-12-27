pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: handover

    readonly property bool fades: Tokens.reducedMotion
    property string other: ""
    readonly property real otherShare: Tokens.unit(share.value)
    readonly property Spring share: Spring { essential: true; feel: Feels.rigid; target: 0 }

    onFadesChanged: letGo()

    function follow(toward: string, amount: real): void {
        other = toward
        share.feel = Feels.track
        share.target = amount
    }
    function passed(from: string, to: string): void {
        const arrived = other === to ? share.value : 0
        other = from
        share.jump(1 - arrived)
        letGo()
    }
    function letGo(): void {
        share.feel = Feels.rigid
        share.target = 0
    }
}
