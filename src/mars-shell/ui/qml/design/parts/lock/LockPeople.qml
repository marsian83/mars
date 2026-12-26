pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: people

    required property list<var> others
    required property real unit
    required property real widest
    property int pending: -1
    readonly property real faceShare: 1.95
    readonly property real gapShare: 0.6
    readonly property real padShare: 0.45
    readonly property real endShare: 0.85
    readonly property real apartShare: 0.4
    readonly property real nameWidest: 11
    readonly property int rowsShown: 2
    readonly property real gap: unit * apartShare
    property int chipsMade: 0
    readonly property var placed: rowsOf(chipsMade)
    readonly property int face: Math.round(unit * faceShare)
    readonly property real chipHeight: face + 2 * unit * padShare

    signal picked(int uid)
    signal dismissed()
    signal typed(string text)

    function pick(uid: int): void {
        dismissed()
        picked(uid)
    }

    function firstName(person: var): string {
        const whole = Format.personName(person)
        const first = whole.split(/\s+/)[0]
        const shared = others.filter(other => Format.personName(other).split(/\s+/)[0] === first).length > 1
        return shared ? whole : first
    }

    function rowsOf(count: int): var {
        const rows = []
        for (let i = 0; i < count; ++i) {
            const width = chips.itemAt(i)?.implicitWidth ?? 0
            const row = rows[rows.length - 1]
            if (row && row.width + gap + width <= widest)
                rows[rows.length - 1] = { width: row.width + gap + width, chips: row.chips.concat(width) }
            else
                rows.push({ width: width, chips: [width] })
        }
        const across = Math.max(0, ...rows.map(row => row.width))
        const spots = []
        rows.forEach((row, line) => {
            let x = (across - row.width) / 2
            for (const width of row.chips) {
                spots.push(Qt.point(x, line * (chipHeight + gap)))
                x += width + gap
            }
        })
        return { across: across, rows: rows.length, spots: spots }
    }

    function heightOf(rows: int): real {
        return rows * chipHeight + Math.max(0, rows - 1) * gap
    }

    function reveal(chip: Item): void {
        if (chip.y < list.contentY)
            list.contentY = chip.y
        else if (chip.y + chip.height > list.contentY + list.height)
            list.contentY = chip.y + chip.height - list.height
    }

    onOthersChanged: order.follow(others.map(person => String(person.uid)))
    Component.onCompleted: order.follow(others.map(person => String(person.uid)))

    implicitWidth: placed.across
    implicitHeight: heightOf(Math.min(rowsShown, placed.rows))

    KeyOrder { id: order }
    Flickable {
        id: list
        anchors.fill: parent
        contentHeight: people.heightOf(people.placed.rows)
        interactive: people.placed.rows > people.rowsShown
        clip: interactive
        boundsBehavior: Flickable.StopAtBounds
        Repeater {
            id: chips
            model: order
            onItemAdded: people.chipsMade = count
            onItemRemoved: people.chipsMade = count
            delegate: Nudge {
                id: chip
                required property int index
                required property string key
                readonly property var person: people.others.find(other => String(other.uid) === key) ?? ({})
                readonly property string shownName: people.firstName(person)
                readonly property real pad: people.unit * people.padShare

                objectName: "lock.person." + person.name
                x: people.placed.spots[index]?.x ?? 0
                y: people.placed.spots[index]?.y ?? 0
                implicitWidth: pad + people.face + people.unit * people.gapShare + name.width + people.unit * people.endShare
                implicitHeight: people.chipHeight
                pressed: tap.pressed
                hovered: hover.hovered
                activeFocusOnTab: true
                onActiveFocusChanged: if (activeFocus) people.reveal(chip)
                Accessible.role: Accessible.Button
                Accessible.name: `Sign in as ${Format.personName(person)}`
                Accessible.onPressAction: people.pick(person.uid)
                Keys.onPressed: event => {
                    if (ListKeys.activates(event)) {
                        event.accepted = true
                        people.pick(person.uid)
                    } else if (event.key === Qt.Key_Escape) {
                        event.accepted = true
                        people.dismissed()
                    } else if (/^[^\x00-\x1f\x7f]+$/.test(event.text)) {
                        event.accepted = true
                        people.typed(event.text)
                    }
                }

                RoundedBox {
                    id: body
                    anchors.fill: parent
                    radius: Tokens.pillCorner(height)
                    color: Theme.alpha("white", tap.pressed ? Tokens.selected : hover.hovered || chip.activeFocus ? Tokens.hoverBare : 0)
                    Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
                }
                Avatar {
                    id: face
                    x: chip.pad
                    anchors.verticalCenter: parent.verticalCenter
                    size: people.face
                    ink: "white"
                    name: Format.personName(chip.person)
                    picture: chip.person.picture ?? ""
                    opacity: people.pending === chip.person.uid ? 0 : 1
                    Behavior on opacity { NumberAnimation { duration: Tokens.stateMs } }
                }
                Spinner {
                    anchors.centerIn: face
                    visible: people.pending === chip.person.uid
                    spinning: visible
                }
                Txt {
                    id: name
                    x: face.x + face.width + people.unit * people.gapShare
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.min(implicitWidth, people.unit * people.nameWidest)
                    elide: Text.ElideRight
                    text: chip.shownName
                    color: "white"
                    size: people.unit
                }
                FocusRing {
                    visible: chip.activeFocus
                    around: body
                    cornerRadius: body.radius
                }
                HoverHandler { id: hover; parent: chip.hits; cursorShape: Qt.PointingHandCursor }
                TapHandler {
                    id: tap
                    parent: chip.hits
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    onTapped: people.pick(chip.person.uid)
                }
            }
        }
    }
}
