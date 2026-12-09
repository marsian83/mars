pragma ComponentBehavior: Bound
import QtQuick

Row {
    id: tail

    required property string shownValue
    required property bool editing
    required property real wordsOpacity
    required property real partsOpacity
    required property bool valueNum
    required property int valueMaxChars
    required property real averageCharWidth
    required property int valueLineDrop
    required property bool check
    required property bool choice
    required property int tickSize
    required property bool busy
    required property Component extra
    required property Component trail
    required property bool detailChevronShown
    required property bool expanded
    required property bool chevron
    required property bool pickable
    readonly property real trailHeight: trailLoader.height

    Txt {
        id: valueText
        visible: tail.shownValue !== "" && !tail.editing
        opacity: tail.wordsOpacity
        height: parent.height
        leftPadding: Tokens.markGap
        text: tail.shownValue
        num: tail.valueNum
        elide: Text.ElideRight
        width: Math.min(implicitWidth, tail.valueMaxChars * font.pixelSize * tail.averageCharWidth + leftPadding)
        color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
        topPadding: tail.valueLineDrop
    }
    Glyph {
        visible: tail.check || tail.choice
        opacity: tail.check ? 1 : 0
        height: parent.height
        width: Tokens.glyph + Tokens.markGap
        leftPadding: Tokens.markGap
        text: Tokens.glyphCheck
        color: Theme.accent
        font.pixelSize: tail.tickSize
    }
    Item {
        visible: tail.busy
        width: Tokens.markGap + busySpinner.width
        height: parent.height
        Spinner { id: busySpinner; x: Tokens.markGap; anchors.verticalCenter: parent.verticalCenter; spinning: tail.busy }
    }
    Loader {
        sourceComponent: tail.extra
        active: tail.extra !== null
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: valueText.visible ? tail.valueLineDrop : 0
    }
    Item {
        visible: tail.trail !== null
        width: Tokens.markGap + trailLoader.width
        height: parent.height
        Loader {
            id: trailLoader
            x: Tokens.markGap
            anchors.verticalCenter: parent.verticalCenter
            sourceComponent: tail.trail
            active: tail.trail !== null
        }
    }
    Item {
        visible: tail.detailChevronShown
        opacity: tail.partsOpacity
        width: Tokens.chevronWidth + Tokens.chevronGap
        height: parent.height
        Glyph {
            x: Tokens.chevronGap
            width: Tokens.chevronWidth
            height: parent.height
            horizontalAlignment: Text.AlignHCenter
            text: Tokens.glyphNext
            color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            font.pixelSize: Tokens.secondary
            renderType: Text.QtRendering
            rotation: 90 * turn.value
        }
        Spring { id: turn; feel: Tokens.springy(Feels.fit); target: tail.expanded ? 1 : 0 }
    }
    Glyph {
        visible: tail.chevron || tail.pickable
        height: parent.height
        width: Tokens.chevronWidth + Tokens.chevronGap
        leftPadding: Tokens.chevronGap
        text: tail.pickable ? Tokens.glyphChoices : Tokens.glyphNext
        color: Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
        font.pixelSize: Tokens.secondary
    }
}
