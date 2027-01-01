pragma ComponentBehavior: Bound
import QtQuick
import QtMultimedia

FocusScope {
    id: viewer

    required property ChatView chatView
    required property Topic rowsTopic
    required property Item covered
    property bool shown: false
    property string currentId

    readonly property var items: shown ? pictures(rowsTopic.list) : []
    readonly property int at: items.findIndex(item => item.id === currentId)
    readonly property var current: items.find(item => item.id === currentId) ?? ({})
    readonly property ViewerMessagePage page: stage.current as ViewerMessagePage
    readonly property MessageMedia media: MessageMedia { message: viewer.current }
    readonly property bool film: media.film && !current.gif
    readonly property string file: current.media ?? ""
    readonly property bool covering: cover.covering

    parent: covered.parent
    x: covered.x
    y: covered.y
    width: covered.width
    height: covered.height
    visible: shown || cover.moving

    function pictures(rows: var): var {
        const found = []
        for (const row of rows)
            if (row.type === "msg")
                for (const message of [row].concat(row.grid ?? []))
                    if (media.viewable.includes(message.kind))
                        found.push(message)
        return found.sort((a, b) => (a.ts ?? 0) - (b.ts ?? 0))
    }
    function openAt(messageId: string): void {
        currentId = messageId
        page?.picture.fit()
        shown = true
        cover.enter()
        forceActiveFocus()
        fetchCurrent()
    }
    function close(): void {
        if (!shown)
            return
        shown = false
        player.stop()
        cover.leave()
        chatView.focusField()
    }
    function step(by: int): void {
        const next = at + by
        if (next < 0 || next >= items.length)
            return
        player.stop()
        currentId = items[next].id
        fetchCurrent()
    }
    function fetchCurrent(): void {
        if (current.id && !current.media)
            Core.call("inbox.fetch", chatView.placeArgs({ message: current.id, open: false }), Core.logged("inbox: fetch for the viewer"))
    }
    function showInChat(): void {
        const id = currentId
        close()
        chatView.seek(id, current.ts ?? 0)
    }

    Keys.onPressed: event => {
        const control = event.modifiers & Qt.ControlModifier
        if (event.key === Qt.Key_Escape)
            close()
        else if (event.key === Qt.Key_Left)
            stage.turn(-1)
        else if (event.key === Qt.Key_Right)
            stage.turn(1)
        else if (event.key === Qt.Key_Home)
            step(-at)
        else if (event.key === Qt.Key_End)
            step(items.length - 1 - at)
        else if (event.key === Qt.Key_Space && film)
            player.playbackState === MediaPlayer.PlayingState ? player.pause() : player.play()
        else if (event.key === Qt.Key_C && control)
            chatView.copyMedia(current)
        else
            page?.picture.zoomedByKey(event)
        event.accepted = true
    }

    BlurredCover {
        id: cover
        anchors.fill: parent
        behind: viewer.covered
        MediaStage {
            id: stage
            objectName: "inbox.viewer"
            anchors.fill: parent
            title: viewer.current.me ? "You" : viewer.current.name ?? ""
            sub: [viewer.current.moment ?? "", viewer.items.length > 1 ? `${viewer.at + 1} of ${viewer.items.length}` : ""]
                 .filter(part => part !== "").join(" · ")
            caption: viewer.current.caption ?? ""
            said: viewer.file === "" && viewer.shown ? "Fetching…" : ""
            entries: viewer.items
            currentKey: viewer.currentId
            keyOf: message => message.id
            page: ViewerMessagePage {
                gutter: stage.gutter
                live: viewer.shown
                film: viewer.film && viewer.file !== ""
                playing: player.playbackState === MediaPlayer.PlayingState
            }
            fingersTurn: viewer.shown && (viewer.page?.picture.zoom ?? 1) <= 1
            media: viewer.page?.picture.shownRect ?? Qt.rect(0, 0, 0, 0)
            strip: viewerStrip
            actions: [{ glyph: Tokens.glyphInbox, tip: "Show in chat", then: () => viewer.showInChat() },
                      { glyph: Tokens.glyphCopy, tip: "Copy (Ctrl+C)", then: () => viewer.chatView.copyMedia(viewer.current) },
                      { glyph: Tokens.glyphOutward, tip: "Open in an app",
                        then: () => Launch.call("spawn.open", { uri: Shell.fileUrl(viewer.file).toString() }, Core.logged("inbox: open outside")) },
                      { glyph: Tokens.glyphClose, tip: "Close (Escape)", then: () => viewer.close() }]
            onStepped: by => viewer.step(by)
            onScrolled: (pixels, angle, phased, at) => viewer.page?.picture.scrolled(pixels, angle, phased, at)
            onDismissed: viewer.close()
            MediaStrip {
                id: viewerStrip
                objectName: "inbox.viewer.strip"
                parent: stage.stripPlace
                width: stage.width
                stills: viewer.items.map(message => viewer.media.stillOf(message))
                at: viewer.at
                towardNext: stage.towardNext
                waits: viewer.page?.picture.loading ?? false
                onPicked: index => viewer.step(index - viewer.at)
            }
        }
    }
    MediaPlayer {
        id: player
        source: viewer.shown && viewer.film ? Shell.fileUrl(viewer.file) : ""
        videoOutput: viewer.page?.output ?? null
        audioOutput: AudioOutput {}
        onSourceChanged: if (source.toString() !== "") play()
    }
}
