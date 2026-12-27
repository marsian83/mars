pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: split

    property var parts: []
    readonly property real blockHeight: 58
    readonly property real gap: 4
    readonly property real least: 92
    readonly property real inset: 10
    readonly property real filledAlpha: 0.28
    readonly property var widths: shared(parts.map(part => part.bytes))

    function shared(sizes: list<real>): var {
        const room = width - gap * Math.max(0, sizes.length - 1)
        const narrowest = Math.min(least, room / Math.max(1, sizes.length))
        const total = sizes.reduce((sum, size) => sum + size, 0)
        const small = sizes.map(size => total <= 0 || room * size / total < narrowest)
        const smallCount = small.filter(isSmall => isSmall).length
        const rest = sizes.reduce((sum, size, at) => small[at] ? sum : sum + size, 0)
        return sizes.map((size, at) => small[at] ? narrowest : (room - narrowest * smallCount) * size / rest)
    }

    width: parent ? parent.width : implicitWidth
    implicitHeight: blockHeight

    Row {
        spacing: split.gap
        Repeater {
            model: split.parts.length
            Item {
                id: block
                required property int index
                readonly property var part: split.parts[index] ?? ({ name: "", bytes: 0 })
                width: Math.max(0, split.widths[index] ?? 0)
                height: split.blockHeight
                Accessible.role: Accessible.StaticText
                Accessible.name: `${name.text} ${size.text}`
                RoundedBox {
                    id: ground
                    anchors.fill: parent
                    radius: Tokens.control
                    color: Theme.alpha(Theme.fg, Tokens.trackAlpha)
                }
                Item {
                    width: block.width * Tokens.unit(block.part.used ?? 0)
                    height: parent.height
                    clip: true
                    RoundedBox {
                        width: block.width
                        height: block.height
                        radius: Tokens.control
                        color: Theme.alpha(Theme.accent, split.filledAlpha)
                    }
                }
                Column {
                    x: split.inset
                    width: Math.max(0, parent.width - 2 * split.inset)
                    anchors.verticalCenter: parent.verticalCenter
                    Txt {
                        id: name
                        width: parent.width
                        elide: Text.ElideRight
                        text: block.part.name
                    }
                    Txt {
                        id: size
                        width: parent.width
                        elide: Text.ElideRight
                        role: "sub"
                        num: true
                        text: Format.driveSize(block.part.bytes)
                    }
                }
            }
        }
    }
}
