pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: typing

    required property var typist
    required property ChatView chatView

    implicitHeight: Tokens.messageGap + body.implicitHeight

    Row {
        id: body
        y: Tokens.messageGap
        spacing: Tokens.messageFaceGap
        Avatar {
            visible: typing.chatView.group
            anchors.verticalCenter: parent.verticalCenter
            size: Tokens.faceS
            name: typing.typist.who ?? ""
            picture: typing.typist.avatar ?? ""
            ink: typing.chatView.inkOf(typing.typist)
        }
        MessageBubble {
            anchors.verticalCenter: parent.verticalCenter
            contentWidth: dots.implicitWidth
            DotsLoader {
                id: dots
                small: true
                color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
            }
        }
    }
}
