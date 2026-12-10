pragma ComponentBehavior: Bound
import QtQuick
import QtQml.Models

DelegateChooser {
    id: barItems

    required property bool locked
    required property string connector
    required property list<string> ends

    signal anchorPlaced(string panel, Item anchor)

    function has(topic: string): bool {
        return Core.catalog.indexOf(topic) >= 0
    }

    function atEnd(id: string): bool {
        return ends.includes(id)
    }

    function of(id: string): Component {
        for (const choice of choices)
            if (choice.roleValue === id)
                return choice.delegate
        return null
    }

    role: "key"

    DelegateChoice {
        roleValue: "notifications"
        BarModule {
            id: logo
            status: false
            glyph: Tokens.glyphBarLogo
            glyphSize: Tokens.barLogoSize
            tooltip: "Notifications"
            leftClick: () => Shell.dispatch("toggle", "notifications")
            Component.onCompleted: barItems.anchorPlaced("notifications", logo)
        }
    }

    DelegateChoice {
        roleValue: "claude"
        ClaudeModule {
            id: claude
            summary: Topic { name: "claude.summary" }
            sessions: Topic { name: "claude.sessions" }
            slideRight: !barItems.atEnd("claude")
            Component.onCompleted: barItems.anchorPlaced("claude", claude.module)
        }
    }

    DelegateChoice {
        roleValue: "calendar"
        ClockModule {
            id: clock
            Component.onCompleted: barItems.anchorPlaced("calendar", clock)
        }
    }

    DelegateChoice {
        roleValue: "media"
        MediaModule {
            id: nowPlaying
            media: Topic { name: "media.now" }
            locked: barItems.locked
            slideRight: !barItems.atEnd("media")
            Component.onCompleted: barItems.anchorPlaced("media", nowPlaying.module)
        }
    }

    DelegateChoice {
        roleValue: "workspaces"
        Workspaces {
            BarLayout.fill: fill
            slots: slotsTopic.rows
            onPick: num => Core.call("hypr.focus_workspace", { num: num })
            Topic { id: slotsTopic; name: "hypr.bar/" + barItems.connector }
        }
    }

    DelegateChoice {
        roleValue: "recording"
        RecordingPill {
            record: Topic { name: "record" }
            slideRight: !barItems.atEnd("recording")
        }
    }

    DelegateChoice {
        roleValue: "privacy"
        PrivacyModule {
            id: privacyItem
            capture: Topic { name: barItems.has("capture") ? "capture" : "" }
            camera: Topic { name: barItems.has("camera.in_use") ? "camera.in_use" : "" }
            microphone: Topic { name: barItems.has("audio.in_use") ? "audio.in_use" : "" }
            slideRight: !barItems.atEnd("privacy")
            Component.onCompleted: barItems.anchorPlaced("privacy", privacyItem.module)
        }
    }

    DelegateChoice {
        roleValue: "inbox"
        InboxModule {
            id: inboxItem
            inbox: Topic { name: barItems.has("inbox.bar") ? "inbox.bar" : "" }
            slideRight: !barItems.atEnd("inbox")
            Component.onCompleted: barItems.anchorPlaced("inbox", inboxItem.module)
        }
    }

    DelegateChoice {
        roleValue: "fileops"
        Loader {
            id: fileJobsModule
            active: (fileJobs.data.active ?? 0) > 0 || !!fileJobs.data.asking || (fileJobs.data.troubled ?? 0) > 0
            visible: active
            sourceComponent: FileJobsModule { summary: fileJobs.data }
            Topic { id: fileJobs; name: barItems.has("fileops.summary") ? "fileops.summary" : "" }
            Component.onCompleted: barItems.anchorPlaced("fileops", fileJobsModule)
        }
    }

    DelegateChoice {
        roleValue: "devices"
        Loader {
            id: devicesModule
            active: linkBar.data.glyph !== undefined
            visible: active
            sourceComponent: DevicesModule { link: linkBar.data }
            Topic { id: linkBar; name: barItems.has("link.bar") ? "link.bar" : "" }
            Component.onCompleted: barItems.anchorPlaced("devices", devicesModule)
        }
    }

    DelegateChoice {
        roleValue: "vpn"
        BarModule {
            id: vpnModule
            readonly property var vpnState: vpn.data.bar ?? null
            visible: vpnState !== null
            glyph: vpnState ? (vpnState.glyph ?? "") : ""
            tooltip: vpnState ? (vpnState.tooltip ?? "") : ""
            glyphColor: {
                const c = vpnState ? (vpnState.class ?? "off") : "off"
                return c === "wait" ? Theme.yellow : c === "blocked" ? Theme.red
                     : c === "off" ? Theme.alpha(Theme.fg, Tokens.tertiaryAlpha) : Theme.fg
            }
            leftClick: () => Shell.dispatch("toggle", "vpn")
            middleClick: () => Core.call("vpn.toggle")
            Topic { id: vpn; name: barItems.has("vpn") ? "vpn" : "" }
            Component.onCompleted: barItems.anchorPlaced("vpn", vpnModule)
        }
    }

    DelegateChoice {
        roleValue: "wifi"
        BarModule {
            id: network
            glyph: wifi.data.glyph ?? ""
            tooltip: wifi.data.tooltip ?? ""
            leftClick: () => Shell.dispatch("toggle", "wifi")
            Topic { id: wifi; name: "wifi.bar" }
            Component.onCompleted: barItems.anchorPlaced("wifi", network)
        }
    }

    DelegateChoice {
        roleValue: "sound"
        BarModule {
            id: sound
            glyph: (audio.data.ready ?? false) ? (audio.data.bar?.glyph ?? "") : ""
            tooltip: (audio.data.ready ?? false) ? (audio.data.bar?.tooltip ?? "") : ""
            leftClick: () => Shell.dispatch("toggle", "sound")
            rightClick: () => Core.call("audio.toggle_mute", { kind: "sink" })
            wheelStep: direction => Core.send("osd.volume", { step: direction > 0 ? "down" : "up" })
            Topic { id: audio; name: barItems.has("audio") ? "audio" : "" }
            Component.onCompleted: barItems.anchorPlaced("sound", sound)
        }
    }

    DelegateChoice {
        roleValue: "bluetooth"
        BarModule {
            id: bt
            glyph: bluetooth.data.glyph ?? ""
            tooltip: bluetooth.data.tooltip ?? ""
            leftClick: () => Shell.dispatch("toggle", "bluetooth")
            Topic { id: bluetooth; name: "bluetooth.bar" }
            Component.onCompleted: barItems.anchorPlaced("bluetooth", bt)
        }
    }

    DelegateChoice {
        roleValue: "cpu"
        BarModule {
            id: cpu
            glyph: Tokens.glyphCpu
            onEntered: Core.call("power.cpu_now", {}, (ok, data) => {
                if (ok && data)
                    cpu.tooltip = data.text ?? ""
            })
            onExited: cpu.tooltip = ""
            leftClick: () => Launch.call("settings.open", { page: "activity" })
        }
    }

    DelegateChoice {
        roleValue: "power"
        BatteryModule {
            id: batteryItem
            battery: Topic { name: "power.battery" }
            awake: Topic { name: "power.awake" }
            Component.onCompleted: barItems.anchorPlaced("power", batteryItem.module)
        }
    }
}
