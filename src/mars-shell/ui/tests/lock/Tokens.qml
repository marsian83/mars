pragma Singleton
import QtQuick

QtObject {
    readonly property bool reducedMotion: Motion.reduced
    readonly property string fontText: "sans"
    readonly property int secondary: 12
    readonly property int weight: Font.Normal
    readonly property int barHeight: 30
    readonly property int barTop: 0
    readonly property int barModuleHeight: 22
    readonly property int barTextInset: 6
    readonly property int barText: 12
    readonly property real lockTravelMm: 36
    readonly property real lockFlickMmS: 100
    readonly property real lockCommitAt: 0.5
    readonly property real lockStretch: 0.06
    readonly property real lockDateFrom: 0.6
    readonly property real lockLineFrom: 0.68
    readonly property real lockMusicFrom: 0.76
    readonly property real lockClockShare: 0.293
    readonly property real lockClockMiddle: 0.418
    readonly property real lockDateTop: 0.238
    readonly property real lockDateShare: 0.0196
    readonly property real lockLineTop: 0.6
    readonly property real lockLineShare: 0.0142
    readonly property real lockLineWidest: 0.6
    readonly property real lockOwnTop: 0.034
    readonly property real lockOwnShare: 0.0169
    readonly property real lockFieldMiddle: 0.668
    readonly property real lockDotShare: 0.0116
    readonly property real lockFailureTop: 0.7
    readonly property real lockFailureShare: 0.0169
    readonly property real lockRiseShare: 0.0124
    readonly property real lockMark: 0.0319
    readonly property int lockCornerInset: 24
    readonly property int lockHandOverMs: 30000
    readonly property real lockNameTop: 0.576
    readonly property real lockNameShare: 0.0225
    readonly property real lockNameWidest: 0.5
    readonly property real lockLineUnderName: 0.618
    readonly property real lockPeopleShare: 0.0145
    readonly property real lockPeopleBottom: 0.04
    readonly property real lockPeopleWidest: 0.8
    readonly property real lockPeopleAboveMusic: 0.02
    readonly property real lockOpeningTop: 0.34
    readonly property real screenFlashAlpha: 0.4
    readonly property int screenFlashEdge: 10
    readonly property real screenFlashEdgeDarker: 2.5
    readonly property int screenFlashArriveMs: 120
    readonly property int screenFlashLeaveMs: 380
    readonly property int screenFlashGoneMs: 1000
    readonly property var screenFlashColours: ({ yellow: "#FFD60A" })

    function unit(x: real): real { return Math.min(1, Math.max(0, x)) }
}
