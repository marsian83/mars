pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: seeker

    required property ChatView chatView
    required property ThreadList thread
    required property Topic rowsTopic
    property string wanted
    property real wantedTs: 0
    property int pages: 0
    property bool mention: false
    property bool asked: false
    readonly property string unreached: "Couldn't get to that message. Try again."

    function start(messageId: string, ts: real): void {
        patience.stop()
        wanted = messageId
        wantedTs = ts
        pages = 0
        mention = false
        asked = false
        Qt.callLater(step)
    }
    function toMention(): void {
        patience.stop()
        wanted = ""
        pages = 0
        mention = true
        if (chatView.chatState.newer)
            chatView.toLatest()
        Qt.callLater(step)
    }
    function stop(why: string): void {
        wanted = ""
        mention = false
        patience.stop()
        if (why !== "")
            chatView.complain(why)
    }
    function oldest(): var {
        for (const row of rowsTopic.rows.all())
            if (row.type === "msg")
                return row
        return null
    }
    function newestForYou(): string {
        const rows = rowsTopic.rows.all()
        for (let i = rows.length - 1; i >= 0; --i)
            if (rows[i].type === "msg" && rows[i].for_you)
                return rows[i].id
        return ""
    }
    function rowShowing(messageId: string): string {
        if (rowsTopic.rows.indexOf(messageId) >= 0)
            return messageId
        const album = rowsTopic.rows.all().find(row => (row.grid ?? []).some(member => member.id === messageId))
        return album ? album.id : ""
    }
    function step(): void {
        if (wanted === "" && !mention)
            return
        if (rowsTopic.rows.count === 0 || (mention && (chatView.chatState.newer || chatView.chatState.loading)))
            return
        const found = mention ? newestForYou() : rowShowing(wanted)
        if (found !== "") {
            stop("")
            thread.reveal(found)
            return
        }
        if (!mention && !chatView.inReplies) {
            goThere()
            return
        }
        const first = oldest()
        if (!mention && wantedTs > 0 && first && first.ts < wantedTs)
            return stop("That message isn't kept here any more")
        if (pages > 0 && chatView.pageState.older_failed)
            return stop(unreached)
        if (pages >= Tokens.messageSeekPages)
            return stop(mention ? "" : "That message is further back than this goes")
        if (chatView.pageState.loading)
            return
        if (!chatView.pageState.more) {
            if (!patience.running)
                patience.start()
            return
        }
        patience.stop()
        pages += 1
        thread.toTop()
        chatView.loadOlder()
    }

    function goThere(): void {
        if (chatView.chatState.loading && !asked)
            return
        if (!asked) {
            asked = true
            chatView.askPage("go_to", { message: wanted })
        } else if (chatView.chatState.not_found === wanted) {
            stop("That message isn't kept here any more")
        } else if (chatView.chatState.not_reached === wanted) {
            stop(unreached)
        }
    }

    Timer {
        id: patience
        interval: Tokens.messageSeekWaitMs
        onTriggered: seeker.stop(seeker.mention ? "" : "That message isn't kept here any more")
    }

    Connections {
        target: seeker.rowsTopic
        function onListChanged() { Qt.callLater(seeker.step) }
    }
    Connections {
        target: seeker.chatView
        function onPageStateChanged() { Qt.callLater(seeker.step) }
        function onKeyChanged() { seeker.stop("") }
    }
}
