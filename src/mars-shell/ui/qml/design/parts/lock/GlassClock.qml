pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: glassClock

    required property var wall
    property rect wallRect: Qt.rect(0, 0, 1, 1)
    property real size: 300
    property string time: Clock.format(Format.clockPattern, Clock.minute)
    property real solid: 0
    property color solidColor: Theme.fg
    property bool morphs: true
    property string previous
    readonly property real density: Screen.devicePixelRatio
    readonly property real tracking: -0.035
    readonly property real colonShare: 0.86
    readonly property real colonLift: 0.035
    readonly property real padShare: 0.22
    readonly property real lens: 0.06
    readonly property real tint: 0.16
    readonly property vector3d sheen: Qt.vector3d(0.42, 0.06, 0.12)
    readonly property real rimShare: 0.005
    readonly property vector3d rimLight: Qt.vector3d(0.3, 0.14, 0.08)
    readonly property real meltBlurShare: 0.07
    readonly property real meltResolution: 0.5
    readonly property real shadowBlurShare: 0.12
    readonly property real shadowDropShare: 0.035
    readonly property real shadowDepth: 0.28
    readonly property font digitFont: Qt.font({ family: digits.name, pixelSize: Math.max(1, Math.round(size)), weight: Font.Black })
    readonly property real digitHeight: zero.tightBoundingRect.height
    readonly property real widestDigit: widest(metrics.font)
    readonly property real cellWidth: widestDigit + tracking * size
    readonly property real colonWidth: colon.advanceWidth * colonShare + tracking * size
    readonly property real pad: Math.round(size * padShare)
    readonly property real baselineAt: pad + digitHeight
    readonly property real melt: Math.sin(Math.PI * Math.min(1, Math.max(0, morph.value)))
    readonly property int cells: 5
    readonly property real leadShift: (Tokens.reducedMotion ? lead.target : lead.value) * cellWidth

    implicitWidth: Math.ceil(glyphs.width - leadShift)
    implicitHeight: glyphs.height

    function widest(face: font): real {
        return Math.max(...Array.from("0123456789", digit => metrics.advanceWidth(digit)))
    }

    function cellOf(text: string, cell: int): string {
        return text.charAt(cell - (cells - text.length))
    }

    Component.onCompleted: {
        previous = time
        lead.jump(lead.target)
    }

    onTimeChanged: {
        if (!morphs) {
            previous = time
            lead.jump(lead.target)
            return
        }
        morph.jump(0)
        morph.target = 1
    }

    FontLoader { id: digits; source: "qrc:/fonts/NunitoBlack-Digits.ttf" }
    FontMetrics { id: metrics; font: glassClock.digitFont }
    TextMetrics { id: zero; font: glassClock.digitFont; text: "0" }
    TextMetrics { id: colon; font: glassClock.digitFont; text: ":" }

    Spring {
        id: morph
        essential: true
        feel: Feels.melt
        value: 1
        target: 1
        onSettled: glassClock.previous = glassClock.time
    }
    Spring {
        id: lead
        essential: true
        feel: Feels.melt
        target: glassClock.cells - glassClock.time.length
    }

    component Glyph: Text {
        required property bool isColon
        y: glassClock.baselineAt - metrics.ascent - (isColon ? glassClock.size * glassClock.colonLift : 0)
        horizontalAlignment: Text.AlignHCenter
        font: glassClock.digitFont
        color: "black"
        renderType: Text.CurveRendering
    }

    component Slot: Item {
        id: slot

        required property int index
        readonly property string glyph: glassClock.cellOf(glassClock.time, index)
        readonly property string was: glassClock.cellOf(glassClock.previous, index)
        readonly property bool isColon: glyph === ":"
        readonly property bool changing: was !== glyph && morph.value < 1
        readonly property real cell: isColon ? glassClock.colonWidth : glassClock.cellWidth

        x: glassClock.pad + glassClock.cellWidth * Math.min(index, 2)
           + (index > 2 ? glassClock.colonWidth + glassClock.cellWidth * (index - 3) : 0)
        width: cell
        height: glyphs.height
        opacity: index === 0 ? 1 - lead.value : 1

        Item {
            id: ink
            x: -glassClock.pad
            width: slot.cell + 2 * glassClock.pad
            height: slot.height

            Glyph {
                width: ink.width
                isColon: slot.isColon
                text: slot.changing ? slot.was : slot.glyph
                opacity: slot.changing ? 1 - morph.value : 1
            }
            Glyph {
                width: ink.width
                isColon: slot.isColon
                visible: slot.changing
                text: slot.glyph
                opacity: morph.value
            }
        }

        onChangingChanged: if (changing) meltCopy.active = true

        Loader {
            id: meltCopy
            anchors.fill: ink
            active: false
            sourceComponent: BlurredCopy {
                source: ink
                visible: slot.changing
                hidesSource: slot.changing
                shrink: glassClock.density * glassClock.meltResolution
                sigma: Math.max(0.01, glassClock.melt * glassClock.size * glassClock.meltBlurShare)
            }
        }
    }

    Item {
        id: drawing
        x: -glassClock.leadShift
        width: glyphs.width
        height: glyphs.height

        Item {
            id: glyphs
            width: Math.ceil((glassClock.cells - 1) * glassClock.cellWidth + glassClock.colonWidth + 2 * glassClock.pad)
            height: Math.ceil(glassClock.digitHeight + 2 * glassClock.pad)

            Repeater {
                model: glassClock.cells
                delegate: Slot {}
            }
        }

        ShaderEffectSource {
            id: glyphMask
            sourceItem: glyphs
            hideSource: true
            textureSize: Qt.size(Math.ceil(glyphs.width * glassClock.density), Math.ceil(glyphs.height * glassClock.density))
            smooth: true
            mipmap: true
            visible: false
        }

        BlurredCopy {
            width: glyphs.width
            height: glyphs.height
            y: glassClock.size * glassClock.shadowDropShare
            opacity: glassClock.shadowDepth
            source: glyphs
            hidesSource: false
            sigma: glassClock.size * glassClock.shadowBlurShare
        }

        ShaderEffect {
            readonly property real share: glassClock.wallRect.width / Math.max(1, glassClock.implicitWidth)
            width: glyphs.width
            height: glyphs.height
            property var mask: glyphMask
            property var wall: glassClock.wall
            property rect wallRect: Qt.rect(glassClock.wallRect.x - glassClock.leadShift * share, glassClock.wallRect.y,
                                            width * share, glassClock.wallRect.height)
            property size texel: Qt.size(1 / Math.max(1, width), 1 / Math.max(1, height))
            property point band: Qt.point(glassClock.pad / Math.max(1, height), glassClock.baselineAt / Math.max(1, height))
            property real lens: glassClock.lens
            property real tint: glassClock.tint
            property vector3d sheen: glassClock.sheen
            property real rimPx: Math.max(1, glassClock.size * glassClock.rimShare)
            property vector3d rimLight: glassClock.rimLight
            property real solid: glassClock.solid
            property color solidColor: glassClock.solidColor
            fragmentShader: "qrc:/shaders/glassdigits.frag.qsb"
        }
    }
}
