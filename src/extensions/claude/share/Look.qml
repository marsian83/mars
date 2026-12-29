import QtQuick
import Mars.Kit

QtObject {
    readonly property int barClawd: Kit.tokens.barSized(13)
    readonly property int barClawdGap: 2
    readonly property color clawdColour: "#D97757"
    readonly property int clawdHero: 20
    readonly property int clawdCompact: 18
    readonly property int clawdVacant: 24
    readonly property real clawdHeadroom: 1.1
    readonly property int heroBelow: 12
    readonly property int heroCompactAbove: 2
    readonly property int heroClawdGap: 12
    readonly property int sessionsListMax: 430
    readonly property int windowMissedMs: 2500
    readonly property int waveAfterMs: 320
    readonly property int workingMark: 18
    readonly property int remoteFoldersMax: 380
    readonly property int usageBarWidth: 54
    readonly property string glyphRemoteControl: "\u{F0454}"
    readonly property string glyphUsage: "\u{F029A}"
    function levelColour(level: string): color {
        return Kit.tokens.batteryTone(level === "warning", level === "critical")
    }
}
