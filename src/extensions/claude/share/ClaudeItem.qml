pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

Reveal {
    id: reveal

    readonly property var summary: summaryTopic.data
    readonly property var usage: usageTopic.data
    readonly property bool signedOut: !!remoteTopic.data.signed_out

    open: (summary.count ?? 0) > 0 || signedOut
    keepRoom: false
    roomBefore: look.barClawdGap

    function jumpToTop(): void {
        const first = sessions.list.length ? sessions.list[0] : null
        if (!first || !first.id)
            return
        ext.call("jump", { id: first.id }, (ok, data) => {
            if (ok && data && data.found)
                ext.call("mark_seen", { ids: [first.id] })
        })
    }

    Extension { id: ext }
    Look { id: look }
    Topic { id: summaryTopic; name: ext.topic("summary") }
    Topic { id: usageTopic; name: ext.topic("usage") }
    Topic { id: remoteTopic; name: ext.topic("remote_control") }
    Topic { id: sessions; name: ext.topic("sessions") }

    BarModule {
        status: false
        iconShown: reveal.revealed
        icon: Component {
            Clawd {
                size: look.barClawd
                mode: reveal.summary.state ?? "quiet"
                color: reveal.signedOut ? Kit.theme.red
                     : mode === "needs" ? look.clawdColour
                     : mode === "working" ? Kit.theme.fg
                     : Kit.theme.alpha(Kit.theme.fg, Kit.tokens.secondaryAlpha)
                Behavior on color { ColorAnimation { duration: Kit.tokens.stateMs } }
                property real asked: reveal.summary.asked ?? 0
                property real questions: reveal.summary.questions ?? 0
                property real _asked: asked
                property real _questions: questions
                onAskedChanged: {
                    if (asked > _asked)
                        questions > _questions ? wave() : hop()
                    _asked = asked
                    _questions = questions
                }
            }
        }
        hasText: !!reveal.usage.bar
        text: reveal.usage.bar ?? ""
        textColor: look.levelColour(reveal.usage.level ?? "")
        tooltip: reveal.summary.tooltip ?? ""
        leftClick: () => ext.toggle("panel")
        rightClick: () => reveal.jumpToTop()
        onEntered: ext.setShown("tooltip", true)
        onExited: ext.setShown("tooltip", false)
    }
}
