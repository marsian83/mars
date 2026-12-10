pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: answers

    required property InstallerFlow flow
    property var sent: ({})

    readonly property var kinds: ({
        hello: ["language"],
        keyboard: ["keyboard"],
        account: ["user", "hostname"],
        passphrase: ["disk_passphrase"],
        wifi: ["wifi"],
        zone: ["timezone"],
        copilot: ["copilot_key"],
        look: ["theme"]
    })

    function accountOf(): var {
        if (flow.password === "")
            return []
        return [{ kind: "user", name: flow.userName, full_name: flow.fullName.trim(), password: flow.password },
                { kind: "hostname", name: flow.hostName }]
    }
    function passphraseOf(): var {
        if (flow.samePass)
            return [{ kind: "disk_passphrase_same_as_login" }]
        if (flow.passphrase === "")
            return []
        return [{ kind: "disk_passphrase", value: flow.passphrase, repeat: flow.passphraseRepeat,
                  accept_weak: flow.passphraseWarned, accept_untypable: flow.passphraseWarned }]
    }
    function of(step: string): var {
        const keyboard = flow.keyboard
        switch (step) {
        case "hello": return [{ kind: "language", locale: flow.language.locale }]
        case "keyboard": return keyboard ? [{ kind: "keyboard", layout: keyboard.layout, variant: keyboard.variant, keymap: keyboard.keymap }] : []
        case "account": return accountOf()
        case "passphrase": return passphraseOf()
        case "wifi": return [{ kind: "wifi", copy_profile: Wifi.connected !== "" }]
        case "zone": return flow.zone !== "" ? [{ kind: "timezone", zone: flow.zone }] : []
        case "copilot": return [{ kind: "copilot_key", key: flow.copilot.answer }]
        case "look": return flow.theme ? [{ kind: "theme", name: flow.themeId }] : []
        }
        return []
    }
    function shareable(answer: var): var {
        return Object.assign({}, answer, { password: undefined, value: undefined, repeat: undefined })
    }
    function signature(list: var): string {
        return JSON.stringify(list.map(answer => answers.shareable(answer)))
    }
    function holdsSecret(list: var): bool {
        return list.some(answer => answer.password !== undefined || answer.value !== undefined)
    }
    function settled(step: string): bool {
        return (kinds[step] ?? []).every(kind => flow.state.answers?.[kind]?.state === "valid")
    }
    function unsent(step: string): var {
        const list = of(step)
        if (list.length === 0)
            return []
        if (holdsSecret(list) || !settled(step) || sent[step] !== signature(list))
            return list
        return []
    }
    function stranded(step: string): bool {
        if (step !== "account" || flow.password !== "" || sent.account === undefined)
            return false
        return sent.account !== signature([{ kind: "user", name: flow.userName, full_name: flow.fullName.trim() },
                                           { kind: "hostname", name: flow.hostName }])
    }
    function remember(step: string, list: var): void {
        sent = Object.assign({}, sent, { [step]: signature(list) })
    }
    function forget(): void {
        sent = ({})
    }
}
