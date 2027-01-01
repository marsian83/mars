pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

Popover {
    id: claude
    contentReady: sessions.ready

    readonly property var summaryData: summary.data
    readonly property var sessionList: sessions.list
    readonly property var remoteData: remoteTopic.data
    readonly property var usageData: usageTopic.data
    property string missed: ""

    function jumpTo(session: var): void {
        ext.call("jump", { id: session.id }, (ok, r) => {
            if (ok && r.found) {
                ext.call("mark_seen", { ids: [session.id] })
                claude.close()
                return
            }
            if (ok)
                claude.couldNotOpen(session.id)
        })
    }
    function couldNotOpen(id: string): void {
        missed = id
        missedTimer.restart()
    }
    function resume(folder: string, chat: var): void {
        ext.call("remote_resume", { folder: folder, id: chat.id }, ok => ok ? claude.close() : claude.couldNotOpen(chat.id))
    }
    function markSeen(ids: var): void {
        ext.call("mark_seen", { ids: ids })
    }

    onKeyPressed: event => {
        if (event.key === Qt.Key_Escape) {
            event.accepted = pages.stepBack()
            return
        }
        if (pages.current !== "main")
            return
        let position = -1
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
            position = 0
        else if (event.key >= Qt.Key_1 && event.key <= Qt.Key_9)
            position = event.key - Qt.Key_1
        else
            return
        if (position < sessionList.length)
            jumpTo(sessionList[position])
        event.accepted = true
    }
    onOpening: {
        missed = ""
        pages.startAt("main")
        sessionScroll.toTop()
    }

    property int seenAsked: 0
    property int seenQuestions: 0
    onSummaryDataChanged: {
        const asked = summaryData.asked ?? 0, questions = summaryData.questions ?? 0
        if (isOpen && asked > seenAsked)
            questions > seenQuestions ? hero.wave() : hero.hop()
        seenAsked = asked
        seenQuestions = questions
    }

    Extension { id: ext }
    Look { id: look }
    Timer { id: missedTimer; interval: look.windowMissedMs; onTriggered: claude.missed = "" }
    Topic { id: summary; name: ext.topic("summary") }
    Topic { id: sessions; name: claude.inUse ? ext.topic("sessions") : "" }
    Topic { id: remoteTopic; name: claude.inUse ? ext.topic("remote_control") : "" }
    Topic { id: usageTopic; name: claude.inUse ? ext.topic("usage") : "" }

    PanelCard {
        id: card

        Pages {
            id: pages
            width: card.contentWidth
            mainName: "Claude"

            Page {
                name: "main"
                Column {
                    width: parent.width
                    ClawdHero {
                        id: hero
                        lively: true
                        mode: claude.summaryData.state ?? "quiet"
                        summary: claude.usageData.signed_out ? "Signed out" : claude.summaryData.summary ?? ""
                        trail: claude.summaryData.unseen ? clearButton : null
                        Component {
                            id: clearButton
                            Button {
                                objectName: "claude.clear"
                                kind: "plain"
                                text: "Clear"
                                onClicked: claude.markSeen(claude.sessionList.filter(s => s.unseen).map(s => s.id))
                                tip: "Mark the finished ones as seen"
                            }
                        }
                    }

                    Grow {
                        width: parent.width
                        ScrollBox {
                            id: sessionScroll
                            width: parent.width
                            maxHeight: look.sessionsListMax
                            Group {
                                width: parent.width
                                visible: claude.sessionList.length > 0
                                Repeater {
                                    model: claude.sessionList
                                    SettingsRow {
                                        id: row
                                        required property var modelData
                                        required property int index
                                        objectName: "claude.session." + index
                                        size: "tall"
                                        indent: true
                                        lead: modelData.from_afar ? look.glyphRemoteControl : ""
                                        iconNames: modelData.from_afar ? null : modelData.icons ?? null
                                        title: modelData.title ?? ""
                                        sub: claude.missed === modelData.id ? (modelData.from_afar ? "Couldn't open it in your browser" : "Its window wasn't found") : (modelData.sub ?? "")
                                        subTone: modelData.needs_you ? "attention" : ""
                                        tip: modelData.prompt ?? ""
                                        clickable: true
                                        onClicked: claude.jumpTo(modelData)
                                        readonly property int workingIndex: claude.sessionList.slice(0, index).filter(s => s.working).length
                                        subLead: modelData.working ? workingMark : null
                                        Component {
                                            id: workingMark
                                            WorkingMark { place: row.workingIndex }
                                        }
                                        trail: modelData.badge ? badge : null
                                        Component {
                                            id: badge
                                            Badge {
                                                tone: "attention"
                                                glyph: row.modelData.badge
                                                TipHover { text: row.modelData.badge_tip ?? "" }
                                            }
                                        }
                                        SecondaryTap {
                                            enabled: !!row.modelData.unseen
                                            holds: false
                                            onAsked: claude.markSeen([row.modelData.id])
                                        }
                                    }
                                }
                            }
                            EmptyState {
                                visible: claude.sessionList.length === 0
                                text: "No sessions running"
                                picture: Component {
                                    Clawd {
                                        size: look.clawdVacant
                                        lively: true
                                        headroom: look.clawdHeadroom
                                        mode: "sleeping"
                                        color: Kit.theme.alpha(Kit.theme.fg, Kit.tokens.quietAlpha)
                                    }
                                }
                            }
                        }
                    }

                    Item { width: 1; height: Kit.tokens.gap; visible: ways.visible }
                    Group {
                        id: ways
                        width: parent.width
                        visible: !!claude.remoteData.installed
                        SettingsRow {
                            objectName: "claude.remote"
                            size: "tall"
                            indent: true
                            lead: look.glyphRemoteControl
                            title: "Remote Control"
                            sub: claude.remoteData.sub ?? ""
                            subTone: claude.remoteData.tone ?? ""
                            chevron: true
                            clickable: true
                            onClicked: pages.enter("remote")
                        }
                        SettingsRow {
                            objectName: "claude.usage"
                            size: "tall"
                            indent: true
                            lead: look.glyphUsage
                            title: "Usage"
                            sub: claude.usageData.sub ?? ""
                            subTone: claude.usageData.tone ?? ""
                            extra: claude.usageData.share !== undefined && claude.usageData.share !== null ? highest : null
                            chevron: true
                            clickable: true
                            onClicked: pages.enter("usage")
                            Component {
                                id: highest
                                LevelBar {
                                    width: look.usageBarWidth
                                    value: claude.usageData.share ?? 0
                                    color: look.levelColour(claude.usageData.level ?? "")
                                }
                            }
                        }
                    }

                    Item { width: 1; height: Kit.tokens.gap }
                    Group {
                        width: parent.width
                        SettingsRow {
                            title: "Keep working with the lid closed"
                            lead: Kit.tokens.glyphLaptop
                            sub: claude.summaryData.lid_awake ? "On · sleeps once Claude is done" : "Only for the next close"
                            trail: Component {
                                Switch {
                                    objectName: "claude.lid"
                                    checked: !!claude.summaryData.lid_awake
                                    act: (on, done) => ext.call("lid_awake", { on: on }, (ok, r) => done(ok, r))
                                }
                            }
                        }
                    }
                }
            }
            Page {
                name: "remote"
                title: "Remote Control"
                RemotePage {
                    control: claude.remoteData
                    ext: ext
                    sessions: claude.sessionList
                    missed: claude.missed
                    onSessionPicked: session => claude.jumpTo(session)
                    onChatPicked: (folder, chat) => claude.resume(folder, chat)
                }
            }
            Page {
                name: "usage"
                title: "Usage"
                UsagePage { usage: claude.usageData; ext: ext }
            }
        }
    }
}
