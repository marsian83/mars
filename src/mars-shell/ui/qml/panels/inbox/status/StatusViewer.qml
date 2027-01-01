pragma ComponentBehavior: Bound
import QtQuick

DarkStage {
    id: postViewer
    property var people: []
    property int personAt: 0
    property int index: 0
    property bool paused: false
    property string said: ""
    readonly property var person: people[personAt] ?? ({ posts: [] })
    readonly property var posts: person.posts ?? []
    readonly property var post: posts[index] ?? ({})
    readonly property bool mine: !!person.me
    readonly property string firstName: (person.short ?? person.name ?? "")
    readonly property real lasts: post.kind === "text" ? Tokens.statusShowMs + Math.max(0, (post.text ?? "").length - Tokens.statusReadFree) * Tokens.statusPerCharMs
                                : ["video", "voice", "audio"].indexOf(post.kind) >= 0 && Number(post.seconds ?? 0) > 0 ? Math.max(1, Number(post.seconds)) * 1000
                                : Tokens.statusShowMs
    property real progress: 0
    property real pressedAt: 0
    property var lookedAt: ({})
    signal addAsked()

    visible: false

    Menu { id: deleteMenu }

    function show(everyone: var, chosen: var): void {
        people = everyone
        lookedAt = ({})
        const at = everyone.findIndex(candidate => candidate.id === chosen.id)
        go(Math.max(0, at), chosen.first_unseen ?? 0)
        visible = true
        keys.forceActiveFocus()
    }
    function close(): void {
        clock.stop()
        stage.end()
        visible = false
    }
    function go(at: int, postIndex: int): void {
        personAt = at
        index = Math.max(0, Math.min(postIndex, posts.length - 1))
        said = ""
        paused = false
        stage.begin()
        stage.films ? clock.stop() : clock.restart()
        look()
    }
    function look(): void {
        const key = `${person.service}/${post.id}`
        if (!post.unseen || lookedAt[key])
            return
        lookedAt[key] = true
        Core.call("inbox.view_status", { service: person.service, id: post.id }, Core.logged("inbox: view status"))
    }
    function next(): void {
        if (index + 1 < posts.length) {
            go(personAt, index + 1)
            return
        }
        const following = people.findIndex((candidate, at) => at > personAt && candidate.unseen && candidate.muted === person.muted)
        if (following < 0)
            close()
        else
            go(following, people[following].first_unseen ?? 0)
    }
    function back(): void {
        if (index > 0)
            go(personAt, index - 1)
        else if (personAt > 0 && !people[personAt - 1].me)
            go(personAt - 1, (people[personAt - 1].posts ?? []).length - 1)
        else
            go(personAt, 0)
    }
    function setPaused(on: bool): void {
        paused = on
        on ? clock.pause() : clock.resume()
    }
    function reply(): void {
        const text = replyField.text.trim()
        if (text === "")
            return
        replyField.text = ""
        Core.call("inbox.send", { service: person.service, chat: person.sender, text: text, reply_to: post.id }, (ok, answer) => {
            postViewer.said = ok ? `Sent to ${postViewer.firstName}` : (answer.msg ?? answer.code ?? "")
        })
    }

    function askDelete(button: Item): void {
        const asked = { service: person.service, chat: "status@broadcast", message: post.id, everyone: true }
        const wasPaused = paused
        setPaused(true)
        deleteMenu.confirmWithAnswer(button, "Delete", "Delete this post?", confirmed => {
            setPaused(wasPaused)
            if (confirmed)
                Core.call("inbox.delete", asked, Core.logged("inbox: delete"))
        })
    }

    Binding {
        target: postViewer
        property: "progress"
        value: stage.share
        when: stage.films
        restoreMode: Binding.RestoreNone
    }

    NumberAnimation {
        id: clock
        target: postViewer
        property: "progress"
        from: 0
        to: 1
        duration: postViewer.lasts
        onFinished: postViewer.next()
    }

    FocusScope {
        id: keys
        anchors.fill: parent
        focus: postViewer.visible
        Keys.onPressed: event => {
            event.accepted = true
            if (event.key === Qt.Key_Escape)
                postViewer.close()
            else if (event.key === Qt.Key_Left)
                postViewer.back()
            else if (event.key === Qt.Key_Right)
                postViewer.next()
            else if (event.key === Qt.Key_Space)
                postViewer.setPaused(!postViewer.paused)
            else
                event.accepted = false
        }

        StatusTop {
            id: heading
            width: parent.width
            viewer: postViewer
        }

        StatusPost {
            id: stage
            x: Tokens.statusStageX
            y: heading.height + Tokens.statusStageY
            width: parent.width - 2 * x
            height: caption.y - y - Tokens.statusStageY
            post: postViewer.post
            service: postViewer.person.service ?? ""
            subInk: postViewer.subInk
            paused: postViewer.paused
            onEnded: postViewer.next()
            onFailed: {
                clock.restart()
                if (postViewer.paused)
                    clock.pause()
            }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                longPressThreshold: 0
                onPressedChanged: {
                    if (pressed) {
                        postViewer.pressedAt = Date.now()
                        postViewer.setPaused(true)
                    }
                }
                onTapped: (point, button) => {
                    postViewer.setPaused(false)
                    if (Date.now() - postViewer.pressedAt > Tokens.statusHoldMs)
                        return
                    point.position.x < stage.width / 3 ? postViewer.back() : postViewer.next()
                }
                onCanceled: postViewer.setPaused(false)
            }
        }

        Txt {
            id: caption
            x: Tokens.statusCaptionX
            y: foot.y - height
            width: parent.width - 2 * x
            visible: text !== ""
            height: visible ? implicitHeight : 0
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
            color: postViewer.ink
            text: postViewer.post.caption ?? ""
        }

        Column {
            id: foot
            anchors.bottom: parent.bottom
            width: parent.width
            spacing: Tokens.chatTailGap
            bottomPadding: Tokens.statusFootBelow
            Field {
                id: replyField
                visible: !postViewer.mine
                anchors.horizontalCenter: parent.horizontalCenter
                width: Tokens.statusReplyWidth
                placeholder: `Reply to ${postViewer.firstName}…`
                onFocusedChanged: postViewer.setPaused(focused)
                onAccepted: postViewer.reply()
                onKeyPressed: event => {
                    if (event.key !== Qt.Key_Escape)
                        return
                    replyField.focus = false
                    keys.forceActiveFocus()
                    event.accepted = true
                }
            }
            Row {
                visible: postViewer.mine
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: Tokens.chatTailGap
                PillButton { text: "Seen by …"; glyph: Tokens.glyphSeen }
                PillButton { text: "Add"; glyph: Tokens.glyphPlus; onClicked: { postViewer.close(); postViewer.addAsked() } }
                PillButton { id: deleteButton; glyph: Tokens.glyphDelete; tip: "Delete this post"; onClicked: postViewer.askDelete(deleteButton) }
            }
            Txt {
                anchors.horizontalCenter: parent.horizontalCenter
                role: "sub"
                color: postViewer.subInk
                text: postViewer.said
            }
        }
    }
}
