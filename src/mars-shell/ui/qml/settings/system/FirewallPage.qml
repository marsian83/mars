pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var firewall: firewallTopic.data
    readonly property string unavailable: firewall.unavailable ?? ""
    readonly property bool listed: !!firewall.read && unavailable === ""
    readonly property bool inEffect: !!firewall.on && !firewall.blocked
    readonly property var allowed: firewall.allowed ?? []
    readonly property var changing: firewall.changing ?? []
    readonly property bool notInEffectNoted: listed && !inEffect && allowed.length > 0
    readonly property bool switchable: listed && changing.length === 0

    function portsOf(allowance: var): string {
        return allowance.ports.length > 0 ? allowance.ports.join(", ") : "All ports"
    }
    function aboutOf(allowance: var): string {
        const what = allowance.about !== "" ? allowance.about : allowance.name !== null ? portsOf(allowance) : ""
        const from = allowance.from.length > 0 ? `From ${allowance.from.join(", ")}` : ""
        return [what, allowance.place ?? "", from].filter(part => part !== "").join(" · ")
    }
    function notInEffectWords(): string {
        return firewall.on ? "Block all incoming connections is on, so none of these can come in."
                           : "The firewall is off, so every connection can come in."
    }

    readonly property SecureBootState secureBoot: SecureBootState {
        told: secureBootTopic.data
        menu: pageMenu
    }
    readonly property bool secureBootShown: secureBoot.applies || secureBoot.unreadable !== ""
    property bool secureBootLooked: false

    function readSecureBootAgainIfFailed(): void {
        if (secureBootLooked || !secureBootTopic.ready)
            return
        secureBootLooked = true
        if (secureBoot.unreadable !== "")
            run("secureboot.read", {}, null)
    }

    Component.onCompleted: readSecureBootAgainIfFailed()

    Topic { id: firewallTopic; name: "firewall" }
    Topic {
        id: secureBootTopic
        name: "secureboot"
        onReadyChanged: page.readSecureBootAgainIfFailed()
    }

    aside: Menu { id: pageMenu }

    component FirewallSwitch: SwitchRow {
        id: switchRow
        values: page.firewall
        act: (change, done) => page.run("firewall.set", change, done)
        enabled: page.switchable
        busy: page.changing.includes(switchRow.key)
    }

    SettingsGroup {
        FirewallSwitch {
            key: "on"
            title: "Firewall"
            sub: page.unavailable !== "" ? page.unavailable : "Turns away incoming connections that aren’t allowed below"
            subError: page.unavailable !== ""
        }
        FirewallSwitch {
            key: "blocked"
            enabled: page.switchable && !!page.firewall.on
            title: "Block all incoming connections"
            sub: "Shuts out everything allowed below, Mars Link included"
        }
    }

    Gap { visible: page.secureBootShown }
    SettingsGroup {
        visible: page.secureBootShown
        SettingsRow {
            title: "Secure Boot"
            sub: page.secureBoot.words
            subTone: page.secureBoot.troubled ? "danger" : ""
            busy: page.secureBoot.enrolling
            below: page.secureBoot.below
            trail: page.secureBoot.trail
        }
    }

    Header { text: "Allowed in"; visible: page.listed }
    PageNote {
        visible: page.notInEffectNoted
        text: page.notInEffectWords()
    }
    Gap { visible: page.notInEffectNoted }
    SettingsGroup {
        visible: page.listed && page.allowed.length > 0
        Repeater {
            model: page.allowed
            SettingsRow {
                required property var modelData
                title: modelData.name ?? page.portsOf(modelData)
                titleLines: 2
                sub: page.aboutOf(modelData)
                faded: !page.inEffect
            }
        }
    }
    PageNote {
        visible: page.listed && page.allowed.length === 0
        role: "empty"
        text: "Nothing is allowed in"
    }
}
