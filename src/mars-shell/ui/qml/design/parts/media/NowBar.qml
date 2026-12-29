pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: bar

    required property var now
    required property var lyrics
    required property var levels
    required property real position
    required property bool canSeek
    signal acted(string cmd)
    signal scrubbed(real seconds)
    signal released(real seconds)

    readonly property bool hasTrack: (now.title ?? "") !== "" && (now.status === "Playing" || now.status === "Paused")
    readonly property bool playing: now.status === "Playing"
    readonly property real length: now.length ?? 0
    readonly property real t: Tokens.reducedMotion ? Math.round(Tokens.unit(open.value)) : open.value
    readonly property real passing: Tokens.reducedMotion ? Math.abs(2 * Tokens.unit(open.value) - 1) : 1
    readonly property real opened: Tokens.unit(t)
    readonly property real flipped: Tokens.unit(flip.value)

    readonly property size pillSize: Qt.size(576, 150)
    readonly property int pillBottom: 56
    readonly property int pillArt: 86
    readonly property int pillArtInset: 32
    readonly property int card: 520
    readonly property int cardBottom: 330
    readonly property int cardCorner: 44
    readonly property int seekBottom: 260
    readonly property int seekHeight: 76
    readonly property int rowBelowCard: 34
    readonly property int controlsBottom: 116
    readonly property int cardTextPad: 28
    readonly property int titleWidth: 420
    readonly property int titleChars: 30
    readonly property int titleDrop: 20
    readonly property real tintBrightest: 80 / 255
    readonly property real tintFall: 0.42
    readonly property real untinted: 0.19
    readonly property real waveLighten: 0.45
    readonly property real shadeAlpha: 0.6
    readonly property real lyricsDim: 0.45
    readonly property int tapSlop: 14
    readonly property int tapMs: 600

    readonly property real cx: width / 2
    readonly property rect pillRect: Qt.rect(cx - pillSize.width / 2, height - pillBottom - pillSize.height, pillSize.width, pillSize.height)
    readonly property rect cardRect: Qt.rect(cx - card / 2, height - cardBottom - card, card, card)
    readonly property rect artRect: Qt.rect(pillRect.x + pillArtInset, pillRect.y + (pillSize.height - pillArt) / 2, pillArt, pillArt)
    readonly property rect box: blend(pillRect, cardRect, t)
    readonly property rect cover: blend(artRect, cardRect, t)
    readonly property real rowY: cardRect.y + card + rowBelowCard
    readonly property point lyricsButton: Qt.point(cardRect.x + card - 22, rowY)

    readonly property color mean: (now.tint ?? "") !== "" ? now.tint : "black"
    readonly property real brightest: Math.max(mean.r, mean.g, mean.b)
    readonly property bool tinted: brightest > 0.03
    readonly property color tintTop: tinted ? scaled(mean, tintBrightest / brightest) : Qt.rgba(untinted, untinted, untinted, 1)
    readonly property color waveColor: Qt.tint(tinted ? scaled(mean, 1 / brightest) : Qt.rgba(0.8, 0.8, 0.8, 1), Qt.rgba(1, 1, 1, waveLighten))

    function lerp(a: real, b: real, k: real): real { return a + (b - a) * k }
    function blend(a: rect, b: rect, k: real): rect {
        return Qt.rect(lerp(a.x, b.x, k), lerp(a.y, b.y, k), lerp(a.width, b.width, k), lerp(a.height, b.height, k))
    }
    function ease(low: real, high: real, k: real): real {
        const u = Tokens.unit((k - low) / (high - low))
        return u * u * (3 - 2 * u)
    }
    function scaled(c: color, k: real): color { return Qt.rgba(c.r * k, c.g * k, c.b * k, 1) }
    function inside(r: rect, x: real, y: real): bool {
        return x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
    }
    function clipped(text: string, chars: int): string {
        return text.length <= chars ? text : text.slice(0, chars - 1).replace(/\s+$/, "") + "…"
    }
    function pillTitle(): string {
        const name = clipped(now.title ?? "", titleChars)
        const who = (now.subtitle ?? "").split(" · ")[0]
        const room = titleChars - name.length - 3
        const tail = who !== "" && room >= 6 ? `<font color="#99ffffff"> · ${Format.escaped(clipped(who, room))}</font>` : ""
        return `<b>${Format.escaped(name)}</b>${tail}`
    }
    function tapAt(x: real, y: real): void {
        const cardOpen = open.target > 0.5
        for (const control of [previous, play, next]) {
            if (control.hits(x, y, cardOpen)) {
                acted(control === play ? "play-pause" : control === previous ? "previous" : "next")
                return
            }
        }
        if (cardOpen && Math.abs(x - lyricsButton.x) <= 32 && Math.abs(y - lyricsButton.y) <= 30)
            flip.target = flip.target > 0.5 ? 0 : 1
        else if (!cardOpen && inside(pillRect, x, y))
            open.target = 1
        else if (cardOpen && inside(cardRect, x, y))
            flip.target = flip.target > 0.5 ? 0 : 1
        else if (cardOpen)
            open.target = flip.target = 0
    }

    onHasTrackChanged: if (!hasTrack) open.target = flip.target = 0
    onVisibleChanged: if (!visible) {
        open.jump(0)
        flip.jump(0)
    }

    Spring { id: open; essential: true; feel: Feels.enter }
    Spring { id: flip; essential: true; feel: Feels.glide }

    Item {
        anchors.fill: parent
        visible: bar.hasTrack
        opacity: bar.passing

        MouseArea {
            anchors.fill: parent
            property point pressedAt
            property double pressedMs: 0
            onPressed: mouse => {
                pressedAt = Qt.point(mouse.x, mouse.y)
                pressedMs = Date.now()
            }
            onReleased: mouse => {
                if (Math.hypot(mouse.x - pressedAt.x, mouse.y - pressedAt.y) < bar.tapSlop && Date.now() - pressedMs < bar.tapMs)
                    bar.tapAt(pressedAt.x, pressedAt.y)
            }
        }

        RoundedBox {
            x: bar.box.x
            y: bar.box.y
            width: bar.box.width
            height: bar.box.height
            radius: bar.lerp(bar.pillSize.height / 2, bar.cardCorner, bar.opened)
            opacity: 1 - bar.ease(0.35, 0.95, bar.t)
            visible: opacity > 0
            clip: true
            gradient: Gradient {
                GradientStop { position: 0; color: bar.tintTop }
                GradientStop { position: 1; color: bar.scaled(bar.tintTop, bar.tintFall) }
            }
            MusicWave {
                x: parent.radius * 0.6
                width: parent.width - parent.radius * 1.2
                height: parent.height
                lineY: parent.height + 2
                levels: bar.levels
                active: bar.playing
                played: 1
                color: bar.waveColor
                opacity: 1 - bar.opened
            }
        }

        RoundImage {
            x: bar.cover.x
            y: bar.cover.y
            width: bar.card
            height: bar.card
            transformOrigin: Item.TopLeft
            scale: bar.cover.width / bar.card
            radius: bar.lerp(bar.pillArt / 2, bar.cardCorner, bar.opened) / scale
            source: (bar.now.art ?? "") !== "" ? "file://" + bar.now.art : ""
        }

        NowBarFace {
            nowBar: bar
            x: bar.cover.x
            y: bar.cover.y
            width: bar.cover.width
            height: bar.cover.height
            visible: bar.opened > 0.01
        }
        Text {
            x: bar.cx + 45 - width / 2
            y: bar.pillRect.y + 26 + bar.t * bar.titleDrop
            width: bar.titleWidth
            opacity: 1 - bar.ease(0, 0.3, bar.t)
            visible: opacity > 0
            text: bar.pillTitle()
            textFormat: Text.StyledText
            color: "white"
            font.family: Tokens.fontText
            font.pixelSize: Tokens.heroText
            elide: Text.ElideRight
            horizontalAlignment: Text.AlignHCenter
            renderType: Text.NativeRendering
        }

        Item {
            anchors.fill: parent
            opacity: bar.ease(0.55, 1, bar.t)
            visible: opacity > 0

            Text {
                x: bar.cardRect.x
                y: bar.rowY - height / 2
                width: 300
                text: bar.now.identity ?? ""
                color: Qt.rgba(1, 1, 1, 0.6)
                font.family: Tokens.fontText
                font.pixelSize: Tokens.headline
                elide: Text.ElideRight
                renderType: Text.NativeRendering
            }
            RoundedBox {
                x: bar.lyricsButton.x - 24
                y: bar.lyricsButton.y - 22
                width: 48
                height: 44
                Concentric.minimum: Tokens.control
                color: Qt.rgba(1, 1, 1, 0.22 * bar.flipped)
            }
            Text {
                x: bar.lyricsButton.x - width / 2
                y: bar.lyricsButton.y - height / 2
                text: Tokens.glyphLyrics
                color: "white"
                opacity: ["none", "missing"].includes(bar.lyrics.state ?? "") ? 0.3 : bar.lerp(0.7, 1, bar.flipped)
                font.family: Tokens.fontGlyph
                font.pixelSize: Tokens.lyricsGlyph
                renderType: Text.NativeRendering
            }
            NowBarSeek {
                x: bar.cardRect.x
                y: bar.height - bar.seekBottom
                width: bar.card
                height: bar.seekHeight
                position: bar.position
                length: bar.length
                levels: bar.levels
                hearing: bar.playing
                canSeek: bar.canSeek && bar.opened > 0.5
                waveColor: bar.waveColor
                onScrubbed: seconds => bar.scrubbed(seconds)
                onReleased: seconds => bar.released(seconds)
            }
        }

        NowBarControl {
            id: previous
            glyph: Tokens.glyphTrackPrevious
            inPill: Qt.point(bar.cx - 77, bar.pillRect.y + 98)
            inCard: Qt.point(bar.cx - 150, bar.height - bar.controlsBottom)
            open: bar.t
        }
        NowBarControl {
            id: play
            glyph: bar.playing ? Tokens.glyphPause : Tokens.glyphPlay
            swap: GlyphSwap { among: [Tokens.glyphPlay, Tokens.glyphPause] }
            inPill: Qt.point(bar.cx + 45, bar.pillRect.y + 98)
            inCard: Qt.point(bar.cx, bar.height - bar.controlsBottom)
            open: bar.t
        }
        NowBarControl {
            id: next
            glyph: Tokens.glyphTrackNext
            inPill: Qt.point(bar.cx + 166, bar.pillRect.y + 98)
            inCard: Qt.point(bar.cx + 150, bar.height - bar.controlsBottom)
            open: bar.t
        }
    }
}
