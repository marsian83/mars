pragma ComponentBehavior: Bound
import QtQuick

Flow {
    id: pills

    property var reactions: []
    property bool answerable: true
    property var who: null
    property bool asked: false
    property var listAskedAt: null
    signal picked(string emoji)
    signal whoWanted()
    signal listWanted(Item pill, var who)
    signal menuWanted(Item pill, real x, real y)

    readonly property string reactionsKey: JSON.stringify(reactions)
    onReactionsKeyChanged: {
        who = null
        asked = false
        listAskedAt = null
    }

    function askWho(): void {
        if (asked)
            return
        asked = true
        whoWanted()
    }
    function answered(names: var): void {
        asked = names !== null
        who = names
        const at = listAskedAt
        listAskedAt = null
        if (at === null || !pointed.hovered)
            return
        if (names !== null && names.length > 0)
            listWanted(at.pill, names)
        else
            menuWanted(at.pill, at.x, at.y)
    }
    function showList(pill: Item, x: real, y: real): void {
        if (who === null) {
            listAskedAt = { pill: pill, x: x, y: y }
            askWho()
        } else if (who.length > 0) {
            listWanted(pill, who)
        } else {
            menuWanted(pill, x, y)
        }
    }

    function tipOf(pill: var): string {
        const names = (who ?? []).find(([emoji]) => emoji === pill.modelData.emoji)?.[1] ?? []
        const named = names.length > 0 ? Format.names(names, pill.modelData.count) : ""
        const act = pill.mine ? "Take yours back" : `React ${pill.modelData.emoji}`
        return named !== "" ? `${named}\n${act}` : act
    }

    readonly property real padX: 7
    readonly property real padY: 1
    readonly property real above: 4
    readonly property real below: 1
    readonly property real wordsAlpha: 0.85
    readonly property real mineAlpha: 0.22
    readonly property real mineEdgeAlpha: 0.55
    readonly property int customEmoji: 16
    readonly property int countGap: 3

    spacing: Tokens.chatMarkGap
    topPadding: above
    bottomPadding: below

    HoverHandler {
        id: pointed
        onHoveredChanged: if (!hovered) pills.listAskedAt = null
    }

    Repeater {
        model: pills.reactions
        delegate: RoundedBox {
            id: pill
            required property var modelData
            readonly property bool mine: !!modelData.mine
            implicitWidth: label.implicitWidth + 2 * pills.padX
            implicitHeight: label.implicitHeight + 2 * pills.padY
            radius: Tokens.pillCorner(height)
            color: mine ? Theme.alpha(Theme.accent, pills.mineAlpha)
                        : Theme.alpha(Theme.fg, Tokens.fill + (hover.hovered && pills.answerable ? Tokens.hover : 0))
            border.width: 1
            border.color: mine ? Theme.alpha(Theme.accent, pills.mineEdgeAlpha) : "transparent"
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
            Row {
                id: label
                anchors.centerIn: parent
                spacing: pills.countGap
                Image {
                    id: customEmoji
                    visible: status === Image.Ready
                    anchors.verticalCenter: parent.verticalCenter
                    width: pills.customEmoji
                    height: pills.customEmoji
                    source: (pill.modelData.picture ?? "") !== "" ? "file://" + pill.modelData.picture : ""
                    sourceSize: Qt.size(Math.ceil(width * Shell.devicePixelRatio(customEmoji)), Math.ceil(height * Shell.devicePixelRatio(customEmoji)))
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                }
                Txt {
                    visible: text !== ""
                    num: true
                    anchors.verticalCenter: parent.verticalCenter
                    text: customEmoji.visible ? (pill.modelData.count > 1 ? String(pill.modelData.count) : "")
                        : pill.modelData.count > 1 ? `${pill.modelData.emoji} ${pill.modelData.count}` : pill.modelData.emoji
                    size: Tokens.secondary
                    color: pill.mine ? Theme.fg : Theme.alpha(Theme.fg, pills.wordsAlpha)
                }
            }
            TipHover {
                id: hover
                enabled: pills.answerable
                text: pills.tipOf(pill)
                cursorShape: Qt.PointingHandCursor
                onHoveredChanged: if (hovered) pills.askWho()
            }
            TapHandler {
                enabled: pills.answerable
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: pills.picked(pill.modelData.emoji)
            }
            SecondaryTap {
                enabled: pills.answerable
                onAsked: (x, y) => pills.showList(pill, x, y)
            }
        }
    }
}
