pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: line

    required property string text
    required property string sub
    required property var words
    required property bool current
    required property bool past
    required property bool canJump
    property real now: 0
    signal clicked()
    signal marked()

    readonly property real upcomingAlpha: 0.28
    readonly property real pastAlpha: 0.42
    readonly property int padX: 6
    readonly property int padY: 4
    readonly property bool timedByWord: (words?.length ?? 0) > 0
    readonly property font lyricFont: Qt.font({ family: Tokens.fontText, pixelSize: Tokens.headline, weight: Font.Bold })

    width: parent ? parent.width : implicitWidth
    implicitHeight: column.implicitHeight + 2 * padY

    onCurrentChanged: {
        if (current)
            litSpring.jump(1)
        litSpring.target = current ? 1 : 0
    }

    Spring {
        id: alphaSpring
        essential: true
        feel: Feels.glide
        target: line.current ? 1 : line.past ? line.pastAlpha : line.upcomingAlpha
        Component.onCompleted: jump(target)
    }
    Spring { id: litSpring; essential: true; feel: Feels.glide; target: 0 }

    TextMetrics { id: space; font: line.lyricFont; text: " " }

    Tint {
        anchors.fill: parent
        Concentric.minimum: Tokens.control
        radius: Concentric.largest
        level: hover.hovered ? Tokens.hoverBare : 0
        firm: press.pressed ? Tokens.selected : 0
    }

    Column {
        id: column
        x: line.padX
        y: line.padY
        width: line.width - 2 * line.padX

        Txt {
            visible: !line.timedByWord
            width: parent.width
            text: line.text
            font: line.lyricFont
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            color: Theme.alpha(Theme.fg, alphaSpring.value)
        }
        Flow {
            visible: line.timedByWord
            width: parent.width
            Repeater {
                model: line.timedByWord ? line.words : []
                SungWord {
                    required property var modelData
                    required property int index
                    text: modelData.text.trim()
                    start: modelData.t
                    end: modelData.end
                    spaced: /\s$/.test(modelData.text) || (index + 1 < line.words.length && /^\s/.test(line.words[index + 1].text))
                    spaceWidth: space.advanceWidth
                    now: line.now
                    singing: line.current
                    lit: litSpring.value
                    alpha: alphaSpring.value
                    font: line.lyricFont
                }
            }
        }
        Txt {
            visible: line.sub !== ""
            width: parent.width
            text: line.sub
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            color: Theme.alpha(Theme.fg, alphaSpring.value)
        }
    }

    HoverHandler { id: hover; enabled: line.canJump; cursorShape: Qt.PointingHandCursor }
    TapHandler {
        id: press
        enabled: line.canJump
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: line.clicked()
    }
    SecondaryTap { onAsked: line.marked() }
}
