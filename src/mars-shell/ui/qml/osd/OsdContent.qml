pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: content

    required property var status
    required property real fadeValue
    required property real barValue
    required property real muteValue
    required property real slashValue
    required property real popValue
    required property real wobbleValue
    required property real growValue

    readonly property bool level: status !== null && status.kind === "level"
    readonly property bool number: level && !!status.number
    readonly property real muteShare: Math.min(1, Math.max(0, muteValue))

    function pushedPastEnd(): void { levelBar.pushedPastEnd() }

    opacity: Math.min(1, Math.max(0, fadeValue))

    OsdIcon {
        x: Tokens.osdIconX
        y: (content.height - height) / 2
        base: content.status ? content.status.icon : ""
        slashable: content.status !== null && content.status.off !== undefined
        level: content.barValue
        muted: content.muteValue
        slash: content.slashValue
        color: Theme.fg
        scale: 1 + content.popValue
        rotation: content.wobbleValue * 180 / Math.PI
    }
    LevelBar {
        id: levelBar
        visible: content.level
        x: Tokens.osdBarStart
        width: content.width - (content.number ? Tokens.osdBarEnd : Tokens.osdTextEnd) - Tokens.osdBarStart
        height: content.height
        value: content.barValue
        thick: Tokens.osdBarThin + Tokens.osdBarGrowth * Math.max(0, content.growValue)
        steps: content.status && content.status.steps ? content.status.steps : 0
        fillAlpha: 1 - Tokens.osdMuteFade * content.muteShare
    }
    Txt {
        visible: content.number
        x: content.width - Tokens.osdBarEnd
        width: Tokens.osdBarEnd - Tokens.osdNumberGap
        height: content.height
        horizontalAlignment: Text.AlignRight
        role: "strong"
        num: true
        text: Math.round(Math.min(1, Math.max(0, content.barValue)) * (content.status ? content.status.top : 1) * 100)
        color: Theme.alpha(Theme.fg, Tokens.osdNumberAlpha - Tokens.osdMutedNumberDrop * content.muteShare)
    }
    Column {
        visible: !content.level
        x: Tokens.osdBarStart
        y: (content.height - height) / 2
        width: content.width - Tokens.osdTextEnd - Tokens.osdBarStart
        Txt {
            width: parent.width
            role: "strong"
            elide: Text.ElideRight
            text: content.status && content.status.text ? content.status.text : ""
            color: Theme.alpha(Theme.fg, Tokens.osdTextAlpha)
        }
        Txt {
            width: parent.width
            visible: text !== ""
            role: "sub"
            elide: Text.ElideRight
            text: content.status && content.status.detail ? content.status.detail : ""
        }
    }
}
