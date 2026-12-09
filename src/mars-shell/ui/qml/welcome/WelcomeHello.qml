pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: hello

    required property string fact

    Column {
        x: Tokens.welcomeInset
        y: Tokens.welcomeHelloAbove
        spacing: Tokens.welcomeLineAbove

        Txt {
            role: "figure"
            text: "Welcome to Mars"
        }
        Txt {
            width: Tokens.welcomeHelloLineWidth
            role: "body"
            wrapMode: Text.Wrap
            text: "Your computer is ready. A minute on the four things you'll use most, then a few to set up."
        }
    }

    WelcomeFact {
        x: hello.width - Tokens.welcomeInset - width
        y: hello.height - Tokens.welcomeFactBelow - height
        width: Tokens.welcomeFactWidth
        align: Text.AlignRight
        text: hello.fact
    }
}
