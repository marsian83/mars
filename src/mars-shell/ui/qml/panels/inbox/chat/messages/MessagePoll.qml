pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: poll

    required property var message
    required property ChatView chatView

    readonly property var options: message.options ?? []
    readonly property int selectable: message.selectable ?? 0
    property var shownVotes: message.votes ?? []
    property var shownChosen: message.chosen ?? []
    readonly property var faces: message.voter_faces ?? []
    property bool warned: false
    readonly property int most: Math.max(0, ...shownVotes)

    implicitWidth: Tokens.pollWidth
    implicitHeight: column.implicitHeight

    onMessageChanged: {
        shownVotes = message.votes ?? []
        shownChosen = message.chosen ?? []
    }

    function choose(index: int): void {
        const chosen = options.map((_, i) => !!shownChosen[i])
        const count = chosen.filter(on => on).length
        if (chosen[index]) {
            chosen[index] = false
        } else if (selectable === 1) {
            chosen.fill(false)
            chosen[index] = true
        } else if (selectable > 1 && count >= selectable) {
            warned = true
            return
        } else {
            chosen[index] = true
        }
        warned = false
        shownVotes = options.map((_, i) => (shownVotes[i] ?? 0) - (shownChosen[i] ? 1 : 0) + (chosen[i] ? 1 : 0))
        shownChosen = chosen
        chatView.vote(message, options.filter((_, i) => chosen[i]))
    }

    Column {
        id: column
        width: poll.width
        Txt {
            width: poll.width
            role: "strong"
            text: poll.message.title ?? ""
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        }
        Txt {
            role: "caption"
            topPadding: Tokens.messageRunGap
            bottomPadding: Tokens.messageGap
            text: poll.message.asks ?? ""
            color: poll.warned ? Theme.orange : Theme.alpha(Theme.fg, Tokens.tertiaryAlpha)
            Behavior on color { ColorAnimation { duration: Tokens.stateMs } }
        }
        Repeater {
            model: poll.options
            delegate: PollOption {
                id: pollOption
                required property string modelData
                required property int index
                width: poll.width
                name: modelData
                votes: poll.shownVotes[index] ?? 0
                share: poll.most > 0 ? (poll.shownVotes[index] ?? 0) / poll.most : 0
                chosen: !!poll.shownChosen[index]
                voters: poll.faces[index] ?? []
                onClicked: poll.choose(index)
                onVotersWanted: poll.chatView.messageMenu.showPeople(poll.message, pollOption, [[pollOption.modelData, pollOption.voters]],
                    pollOption.chosen ? [pollOption.modelData] : [], false, () => poll.choose(pollOption.index))
            }
        }
    }
}
