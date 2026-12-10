pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: answers

    required property InstallerFlow flow
    readonly property var values: flow.values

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

    function valid(kind: string): bool {
        return flow.state.answers?.[kind]?.state === "valid"
    }
    function userKept(): bool {
        const user = values.user ?? null
        return user !== null && valid("user") && user.name === flow.userName && (user.full_name ?? "") === flow.fullName.trim()
    }
    function hostnameKept(): bool {
        return valid("hostname") && values.hostname === flow.hostName
    }
    function accountOf(): var {
        const hostname = { kind: "hostname", name: flow.hostName }
        if (flow.password !== "")
            return [{ kind: "user", name: flow.userName, full_name: flow.fullName.trim(), password: flow.password }, hostname]
        return userKept() && !hostnameKept() ? [hostname] : []
    }
    function passphraseOf(): var {
        if (flow.samePass)
            return [{ kind: "disk_passphrase_same_as_login", accept_weak: flow.warnedWeak }]
        if (flow.passphrase === "")
            return []
        return [{ kind: "disk_passphrase", value: flow.passphrase, repeat: flow.passphraseRepeat,
                  accept_weak: flow.warnedWeak, accept_untypable: flow.warnedUntypable }]
    }
    function wifiOf(): var {
        return Wifi.connected !== "" ? [{ kind: "wifi", copy_profile: true, ssid: Wifi.connected }] : [{ kind: "wifi", copy_profile: false }]
    }
    function of(step: string): var {
        const keyboard = flow.keyboard
        switch (step) {
        case "hello": return [{ kind: "language", locale: flow.language.locale }]
        case "keyboard": return keyboard ? [{ kind: "keyboard", layout: keyboard.layout, variant: keyboard.variant, keymap: keyboard.keymap }] : []
        case "account": return accountOf()
        case "passphrase": return passphraseOf()
        case "wifi": return wifiOf()
        case "zone": return flow.zone !== "" ? [{ kind: "timezone", zone: flow.zone }] : []
        case "copilot": return [{ kind: "copilot_key", key: flow.copilot.answer }]
        case "look": return flow.theme ? [{ kind: "theme", name: flow.themeId }] : []
        }
        return []
    }
    function held(step: string): bool {
        switch (step) {
        case "hello": return values.locale === flow.language.locale
        case "keyboard": return values.keyboard?.layout === flow.keyboard?.layout && (values.keyboard?.variant ?? "") === flow.keyboard?.variant
        case "passphrase": return flow.samePass && flow.state.passphrase_same_as_login === true
        case "wifi": return (values.wifi_ssid ?? "") === Wifi.connected
        case "zone": return values.zone === flow.zone
        case "copilot": return values.copilot === false && flow.copilot.answer === null
        case "look": return values.theme === flow.themeId
        }
        return false
    }
    function holdsSecret(list: var): bool {
        return list.some(answer => answer.password !== undefined || answer.value !== undefined)
    }
    function settled(step: string): bool {
        return (kinds[step] ?? []).every(kind => answers.valid(kind))
    }
    function unsent(step: string): var {
        const list = of(step)
        if (list.length === 0)
            return []
        if (step === "account" || holdsSecret(list) || !settled(step) || !held(step))
            return list
        return []
    }
    function stranded(step: string): bool {
        return step === "account" && flow.password === "" && (values.user ?? null) !== null && !userKept()
    }
}
