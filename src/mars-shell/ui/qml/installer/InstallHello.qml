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
    extraText: InstallerWords.hello.tryFirst
    backShown: false
    onProceeded: {
        busy = true
        flow.answer("language", { locale: flow.language.locale }, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.flow.toast.offer(InstallerCodeWords.replyWords(reply))
                return
            }
            page.flow.forward()
        })
    }
    onExtraClicked: Qt.quit()

    Column {
        spacing: Tokens.gap

        Txt {
            visible: !Engine.connected
            role: "caption"
            text: InstallerWords.hello.waiting
        }
        Button {
            kind: "link"
            text: InstallerWords.repair.link
            enabled: Engine.connected
            onClicked: page.flow.startRepair()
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
