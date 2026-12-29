pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick

QtObject {
    id: swaps

    readonly property string spinner: "spinner"
    readonly property int measuredAt: 1000
    readonly property real middleOverBaseline: 0.355
    readonly property FontMetrics measure: FontMetrics {
        font.family: Tokens.fontGlyph
        font.pixelSize: swaps.measuredAt
    }
    readonly property list<var> drawings: [
        { first: Tokens.glyphMic, second: Tokens.glyphSend, file: "MicToSend.qml" },
        { first: Tokens.glyphPlay, second: Tokens.glyphPause, file: "PlayToPause.qml" },
        { first: Tokens.glyphPlay, second: Tokens.glyphClose, file: "PlayToClose.qml" },
        { first: Tokens.glyphMic, second: Tokens.glyphMicOff, file: "MicToOff.qml" },
        { first: Tokens.glyphVideoCall, second: Tokens.glyphVideoOff, file: "CameraToOff.qml" },
        { first: Tokens.glyphSeen, second: Tokens.glyphHidden, file: "SeenToHidden.qml" },
        { first: Tokens.glyphStarred, second: Tokens.glyphStar, file: "StarFills.qml" },
        { first: Tokens.glyphHeartOutline, second: Tokens.glyphHeart, file: "HeartFills.qml" },
        { first: Tokens.glyphCopy, second: Tokens.glyphCheck, file: "CopyToCheck.qml" },
        { first: Tokens.glyphRecord, second: Tokens.glyphStop, file: "RecordToStop.qml" },
        { first: Tokens.glyphDown, second: Tokens.glyphUp, file: "DownToUp.qml" },
        { first: Tokens.glyphCollapse, second: Tokens.glyphExpand, file: "CollapseToExpand.qml" }
    ]
    readonly property list<var> endings: [
        { second: spinner, file: "CurlToSpinner.qml" },
        { second: Tokens.glyphCheck, file: "SinkToCheck.qml" }
    ]

    function widest(glyphs: var, size: int): real {
        return Math.max(...glyphs.map(glyph => measure.advanceWidth(glyph))) * size / measuredAt
    }
    function drawn(file: string): Component { return Qt.createComponent(Qt.resolvedUrl(file)) }
    function between(left: string, wanted: string, own: Component): var {
        if (Tokens.reducedMotion)
            return { first: left, second: wanted, drawing: drawn("Melt.qml") }
        if (own !== null)
            return { first: left, second: wanted, drawing: own }
        const pair = drawings.find(pair => pair.first === left && pair.second === wanted || pair.first === wanted && pair.second === left)
        if (pair)
            return { first: pair.first, second: pair.second, drawing: drawn(pair.file) }
        const ending = endings.find(end => end.second === wanted || end.second === left)
        if (ending)
            return { first: ending.second === wanted ? left : wanted, second: ending.second, drawing: drawn(ending.file) }
        return { first: left, second: wanted, drawing: drawn("Melt.qml") }
    }
}
