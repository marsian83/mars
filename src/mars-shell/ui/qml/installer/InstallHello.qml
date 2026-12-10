pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    hero: true
    title: flow.language.hello
    line: InstallerWords.hello.line
    nextText: InstallerWords.hello.install
    nextEnabled: Engine.connected
    nextWhy: InstallerWords.hello.waiting
    backShown: false
    onProceeded: flow.next()

    Column {
        spacing: Tokens.gap

        Txt {
            visible: !Engine.connected
            role: "caption"
            text: InstallerWords.hello.waiting
        }
        Row {
            spacing: Tokens.gap
            Button {
                kind: "link"
                text: InstallerWords.hello.tryFirst
                enabled: Engine.connected && !page.busy
                onClicked: page.flow.tryMars()
            }
            Button {
                kind: "link"
                text: InstallerWords.repair.link
                enabled: Engine.connected && !page.busy
                onClicked: page.flow.repairs.start()
            }
        }
        Txt {
            width: Tokens.welcomeHelloLineWidth
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }

    PlanetFact {
        parent: page
        x: page.width - Tokens.welcomeInset - width
        y: page.height - Tokens.welcomeFactBelow - height
        width: Tokens.welcomeFactWidth
        align: Text.AlignRight
        heading: InstallerWords.factHeading
        text: InstallerWords.fact
    }
}
