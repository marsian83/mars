#!/usr/bin/env python3
import re
import sys
from pathlib import Path

QML = Path(__file__).resolve().parent.parent / "ui" / "qml"
SHARED = "design/"
NOT_SHIPPED = ("dev/",)
SWITCH = re.compile(r"\breducedMotion\b|\bMotion\.reduced\b")
ASKS_THE_SWITCH = re.compile(rf"{SWITCH.pattern}|\bOnScreen\.decorates\b")
RAW_ANIMATION = re.compile(r"\b(?:Number|Property|Rotation|Path|Vector3d|Smoothed|Spring|Frame)Animation(?:\s+on\s+[\w.]+)?\s*\{|\b[A-Z]\w*Animator\b[^{]*\{")
FADE = re.compile(r'\b(?:Behavior|NumberAnimation) on opacity\b|property: "opacity"|\bOpacityAnimator\b')
ENDLESS = re.compile(r"\bAnimation\.Infinite\b|\bFrameTicker\s*\{")
REPEATING_TIMER = re.compile(r"\brepeat: true\b")

ALLOWED = {
    "bar/Workspaces.qml": "follows the fingers",
    "browser/WebWindowFinish.qml": "drawn only on the website",
    "design/base/Caret.qml": "the text cursor's blink",
    "design/base/Tint.qml": "a tint",
    "design/drag/BoxDraw.qml": "scrolls while the pointer is held at an edge",
    "design/glyphs/TurningGlyph.qml": "says it is working",
    "design/motion/FlashWash.qml": "a tint",
    "design/motion/Parallax.qml": "stands still through DepthPose.moves",
    "design/motion/PopIn.qml": "starts springs, one after the other",
    "design/pages/SettingsPage.qml": "asks again, draws nothing",
    "design/parts/call/Viewfinder.qml": "a clock",
    "design/parts/voice/VoicePill.qml": "shows the voice",
    "design/rows/RowFlash.qml": "a tint",
    "design/scroll/SidewaysStroke.qml": "follows the fingers",
    "design/status/GlyphSpinner.qml": "says it is working",
    "design/status/Spinner.qml": "says it is working",
    "lens/LensCanvas.qml": "drawn through CoverPose",
    "overview/OverviewPinch.qml": "follows the fingers",
    "panels/inbox/status/StatusViewer.qml": "progress",
    "panels/media/PlayClock.qml": "progress",
}


def runs_without_end(name, line):
    return ENDLESS.search(line) or (name.startswith(SHARED) and REPEATING_TIMER.search(line))


def needs_leave(name, line):
    return runs_without_end(name, line) or (RAW_ANIMATION.search(line) and not FADE.search(line))


def faults_in(name, text):
    shared = name.startswith(SHARED)
    if not shared and SWITCH.search(text):
        yield 'reads "reducedMotion": only parts in design/ ask the switch'
    if name in ALLOWED or (shared and ASKS_THE_SWITCH.search(text)):
        return
    for number, line in enumerate(text.splitlines(), 1):
        if runs_without_end(name, line):
            yield f"line {number} runs without end and doesn't stop for Reduce motion"
        elif needs_leave(name, line):
            yield f"line {number} moves something without a Spring, so Reduce motion can't still it"


def main():
    texts = {path.relative_to(QML).as_posix(): path.read_text() for path in sorted(QML.rglob("*.qml"))}
    shipped = {name: text for name, text in texts.items() if not name.startswith(NOT_SHIPPED)}
    faults = [f"{name}: {fault}" for name, text in shipped.items() for fault in faults_in(name, text)]
    faults += [f"{name}: allowed in tools/motionrules.py, but has nothing to allow" for name in ALLOWED
               if not any(needs_leave(name, line) for line in shipped.get(name, "").splitlines())]
    if faults:
        print("\n".join(faults))
        print("Use a Spring or a part of design/motion, gate a loop on OnScreen.decorates,"
              " or say in tools/motionrules.py why it stays (ui/DESIGN-RULES.md, Reduce motion).")
        sys.exit(1)


main()
