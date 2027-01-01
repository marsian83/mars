pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    readonly property var presets: ({ warm: "Warm", clear: "Clear", headphones: "Headphones", voice: "Voice", clean: "Clean", flat: "Flat" })
    readonly property var outputPresets: ["warm", "clear", "headphones", "flat"]
    readonly property var inputPresets: ["voice", "clean", "flat"]
    readonly property var kinds: ({
        width: "Width",
        bass: "Bass Enhancer",
        exciter: "Exciter",
        equalizer: "Equalizer",
        compressor: "Compressor",
        multiband: "Multiband Compressor",
        limiter: "Limiter",
        gate: "Gate",
        noise: "Noise Removal",
        leveler: "Voice Leveler",
        de_esser: "De-esser"
    })
    readonly property var addable: ["equalizer", "bass", "width", "exciter", "compressor", "multiband", "limiter"]
    readonly property var laterInput: [["Pitch Shift", "A higher or lower voice"], ["Voice Character", "How big you sound, without changing pitch"], ["Robot and Radio", "Fun filters"]]
    readonly property var addableInput: ["noise", "gate", "equalizer", "leveler", "compressor", "de_esser", "limiter"]
    readonly property var about: ({
        width: "Raises what differs between left and right, so the sound spreads wider than the speakers are apart.",
        bass: "Adds overtones above low notes, so speakers that can't play deep bass still sound like they do.",
        exciter: "Adds overtones up high for brightness and detail.",
        equalizer: "Raises or lowers ranges of pitch.",
        compressor: "Turns loud parts down past the threshold, then brings everything up with makeup. Quiet details get louder.",
        multiband: "A compressor for each range of pitch, so loud bass doesn't pump the voices.",
        limiter: "Never lets the sound past the ceiling. The last guard against clipping.",
        gate: "Silences the mic below a threshold, like typing and room hum between words.",
        noise: "Takes out fans, keyboard and street noise while keeping your voice.",
        leveler: "Keeps you equally loud whether you lean in or sit back.",
        de_esser: "Tames harsh \"s\" and \"t\" sounds in your voice."
    })
    readonly property var fields: ({
        width: [["side", "Sides"]],
        bass: [["amount", "Amount"], ["up_to", "Up To"]],
        exciter: [["amount", "Amount"], ["from", "From"]],
        equalizer: [["input", "Input"]],
        compressor: [["threshold", "Threshold"], ["ratio", "Ratio"], ["knee", "Knee"], ["attack", "Attack"], ["release", "Release"], ["makeup", "Makeup"]],
        multiband: [["low_until", "Low Up To"], ["high_from", "High From"]],
        limiter: [["input", "Input"], ["ceiling", "Ceiling"], ["release", "Release"]],
        gate: [["threshold", "Threshold"], ["range", "Reduction"], ["attack", "Attack"], ["hold", "Hold"], ["release", "Release"]],
        noise: [["threshold", "Strictness"]],
        leveler: [["target", "Target"], ["boost", "Most Boost"], ["speed", "Speed"]],
        de_esser: [["from", "Frequency"], ["threshold", "Threshold"], ["ratio", "Ratio"]]
    })
    readonly property var kindUnits: ({ noise: { threshold: "percent" } })
    readonly property var bandFields: [["freq", "Frequency"], ["gain", "Gain"], ["q", "Q"]]
    readonly property var dynamicsFields: [["threshold", "Threshold"], ["ratio", "Ratio"], ["attack", "Attack"], ["release", "Release"], ["makeup", "Makeup"]]
    readonly property var bandNames: ["Low", "Middle", "High"]
    readonly property var shapes: ({ bell: "Bell", low_shelf: "Low Shelf", high_shelf: "High Shelf", high_pass: "High Pass", low_pass: "Low Pass", notch: "Notch" })
    readonly property var units: ({
        side: "dB", amount: "dB", input: "dB", gain: "dB", threshold: "dB", knee: "dB", makeup: "dB", ceiling: "dB",
        up_to: "Hz", from: "Hz", freq: "Hz", low_until: "Hz", high_from: "Hz",
        attack: "ms", release: "ms", ratio: "ratio", q: "q",
        range: "dB", target: "dB", boost: "dB", hold: "ms", speed: "ms"
    })
    readonly property string minus: "−"

    readonly property var logUnits: ["Hz", "ms", "ratio", "q"]

    function presetLine(tuning: var): string {
        if (tuning.preset === null)
            return "Custom"
        const preset = presets[tuning.preset] ?? tuning.preset
        return tuning.edited ? preset + ", Edited" : preset
    }
    function unitOf(kind: string, key: string): string {
        return (kindUnits[kind] ?? {})[key] ?? units[key] ?? "dB"
    }
    function logScale(unit: string): bool {
        return logUnits.indexOf(unit) >= 0
    }
    function rounded(unit: string, v: real): real {
        if (unit === "Hz")
            return Number(v.toPrecision(3))
        if (unit === "ms")
            return v < 10 ? Math.round(v * 10) / 10 : Math.round(v)
        if (unit === "q")
            return Math.round(v * 100) / 100
        if (unit === "percent")
            return Math.round(v)
        return Math.round(v * 10) / 10
    }
    function db(v: real): string {
        const size = Math.abs(v).toFixed(Math.abs(v) % 1 ? 1 : 0)
        return (v > 0 ? "+" : v < 0 ? minus : "") + size + " dB"
    }
    function hz(v: real): string {
        return v < 1000 ? Math.round(v) + " Hz" : (v / 1000).toFixed(v < 10000 ? 1 : 0) + " kHz"
    }
    function shown(unit: string, v: real): string {
        switch (unit) {
        case "dB": return db(v)
        case "Hz": return hz(v)
        case "ms": return (v < 10 ? v.toFixed(1) : Math.round(v)) + " ms"
        case "ratio": return (v < 10 && v % 1 ? v.toFixed(1) : Math.round(v)) + ":1"
        case "percent": return Math.round(v) + "%"
        default: return v.toFixed(2)
        }
    }
    function summary(stage: var): string {
        switch (stage.kind) {
        case "width": return "Sides " + db(stage.side)
        case "bass": return db(stage.amount) + " up to " + hz(stage.up_to)
        case "exciter": return db(stage.amount) + " from " + hz(stage.from)
        case "equalizer": return stage.bands.length + (stage.bands.length === 1 ? " band, " : " bands, ") + db(stage.input) + " in"
        case "compressor": return shown("ratio", stage.ratio) + " over " + db(stage.threshold)
        case "multiband": return stage.bands.map(b => b.on ? shown("ratio", b.ratio) : "off").join(" · ")
        case "limiter": return "Ceiling " + db(stage.ceiling)
        case "gate": return "Below " + db(stage.threshold)
        case "noise": return Math.round(stage.threshold) + "% strict"
        case "leveler": return "To " + db(stage.target) + ", up to " + db(stage.boost)
        case "de_esser": return hz(stage.from) + ", " + db(stage.threshold)
        }
        return ""
    }
}
