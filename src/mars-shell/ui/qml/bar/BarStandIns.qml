pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property var byId: ({
        notifications: { name: "Mars logo" },
        workspaces: { name: "Workspaces" },
        claude: { name: "Claude", clawd: true },
        calendar: { name: "Clock" },
        media: { name: "Now Playing", glyph: Tokens.glyphMusic, text: "Now Playing" },
        privacy: { name: "Camera, microphone and screen use", glyph: Tokens.glyphCamera },
        recording: { name: "Screen recording", glyph: Tokens.glyphRecord },
        inbox: { name: "Inbox", glyph: Tokens.glyphInbox },
        fileops: { name: "File copies", glyph: Tokens.glyphArriving },
        devices: { name: "Phones & Tablets", glyph: Tokens.glyphPhone },
        vpn: { name: "VPN", glyph: Tokens.glyphVpnOff },
        wifi: { name: "Wi-Fi" },
        sound: { name: "Sound" },
        bluetooth: { name: "Bluetooth" },
        cpu: { name: "Processor" },
        power: { name: "Battery", glyph: Tokens.glyphBattery }
    })

    function of(id: string): var {
        return byId[id] ?? { name: id }
    }
}
