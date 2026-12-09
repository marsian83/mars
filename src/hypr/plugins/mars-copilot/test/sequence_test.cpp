// mars-copilot: unit tests for the sequence (each choice on a holding and a non-holding key, keys held
// back and flushed, one-shots ended by a key, a click or the timeout, owed releases carried over); make test.
#include "../sequence.hpp"

#include <cstdio>
#include <string>
#include <vector>

using namespace mars_copilot;

namespace {

    constexpr uint32_t META = CODE_LEFT_META, SHIFT = CODE_LEFT_SHIFT, F23 = 193, T = 20, C = 46, ESC = 1;
    const std::vector<uint32_t> PRESS = {META, SHIFT, F23};

    int g_failures = 0;
    int g_checks   = 0;

    SStep cur() {
        return {.current = true};
    }

    SStep down(uint32_t code, uint32_t ms) {
        return {.current = false, .code = code, .pressed = true, .timeMs = ms};
    }

    SStep up(uint32_t code, uint32_t ms) {
        return {.current = false, .code = code, .pressed = false, .timeMs = ms};
    }

    std::string text(const std::vector<SStep>& steps) {
        std::string out;
        for (const auto& s : steps) {
            if (!out.empty())
                out += " ";
            out += s.current ? std::string{"current"} : std::to_string(s.code) + (s.pressed ? "+" : "-") + "@" + std::to_string(s.timeMs);
        }
        return out.empty() ? "(swallowed)" : out;
    }

    void expect(const std::string& name, const std::vector<SStep>& got, const std::vector<SStep>& want) {
        g_checks++;
        if (got == want)
            return;
        g_failures++;
        std::printf("FAIL %s: got %s, wanted %s\n", name.c_str(), text(got).c_str(), text(want).c_str());
    }

    void expectTrue(const std::string& name, bool ok) {
        g_checks++;
        if (ok)
            return;
        g_failures++;
        std::printf("FAIL %s\n", name.c_str());
    }

    CSequence make(eTarget target, bool holds, uint32_t burstMs = 3) {
        return CSequence{SSetup{.press = PRESS, .holds = holds, .burstMs = burstMs, .target = target}};
    }

    // the Copilot key's presses at 100, 101 and 102 ms
    void tap(CSequence& seq, const std::string& name, const std::vector<SStep>& onTrigger) {
        expect(name + ": Super held back", seq.key(META, true, 100, true), {});
        expect(name + ": Shift held back", seq.key(SHIFT, true, 101, true), {});
        expect(name + ": trigger", seq.key(F23, true, 102, true), onTrigger);
    }

    void rightCtrlHolding() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        tap(seq, "right ctrl, holding", {down(CODE_RIGHT_CTRL, 102)});
        expectTrue("right ctrl, holding: nothing held back once down", !seq.holdingBack());
        expect("right ctrl, holding: C goes on", seq.key(C, true, 300, true), {cur()});
        expect("right ctrl, holding: C up goes on", seq.key(C, false, 350, true), {cur()});
        expect("right ctrl, holding: first key up lets go of Ctrl", seq.key(F23, false, 400, true), {up(CODE_RIGHT_CTRL, 400)});
        expect("right ctrl, holding: Shift up swallowed", seq.key(SHIFT, false, 401, true), {});
        expect("right ctrl, holding: Super up swallowed", seq.key(META, false, 402, true), {});
        expect("right ctrl, holding: then keys are plain", seq.key(T, true, 500, true), {cur()});
    }

    void rightCtrlHoldingOtherOrder() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        tap(seq, "right ctrl, released Super first", {down(CODE_RIGHT_CTRL, 102)});
        expect("right ctrl, released Super first: Ctrl up", seq.key(META, false, 400, true), {up(CODE_RIGHT_CTRL, 400)});
        expect("right ctrl, released Super first: F23 up swallowed", seq.key(F23, false, 401, true), {});
        expect("right ctrl, released Super first: Shift up swallowed", seq.key(SHIFT, false, 402, true), {});
        expect("right ctrl, released Super first: a later Super is held back", seq.key(META, true, 600, true), {});
        expect("right ctrl, released Super first: and goes on with its release", seq.key(META, false, 650, true), {down(META, 600), cur()});
    }

    void rightCtrlOneShot() {
        auto seq = make(eTarget::RIGHT_CTRL, false);
        tap(seq, "right ctrl, one-shot", {down(CODE_RIGHT_CTRL, 102)});
        expect("right ctrl, one-shot: F23 up swallowed", seq.key(F23, false, 103, true), {});
        expect("right ctrl, one-shot: Shift up swallowed", seq.key(SHIFT, false, 103, true), {});
        expect("right ctrl, one-shot: Super up swallowed", seq.key(META, false, 104, true), {});
        expect("right ctrl, one-shot: C goes on with Ctrl down", seq.key(C, true, 900, true), {cur()});
        expect("right ctrl, one-shot: C up lets go of Ctrl after it", seq.key(C, false, 950, true), {cur(), up(CODE_RIGHT_CTRL, 950)});
        expect("right ctrl, one-shot: the next key is plain", seq.key(C, true, 1000, true), {cur()});
        expect("right ctrl, one-shot: and its release too", seq.key(C, false, 1050, true), {cur()});
    }

    void superShiftHolding() {
        auto seq = make(eTarget::SUPER_SHIFT, true);
        expect("super+shift, holding: Super goes on at once", seq.key(META, true, 100, true), {cur()});
        expect("super+shift, holding: Shift goes on at once", seq.key(SHIFT, true, 101, true), {cur()});
        expectTrue("super+shift, holding: nothing held back", !seq.holdingBack());
        expect("super+shift, holding: trigger swallowed", seq.key(F23, true, 102, true), {});
        expect("super+shift, holding: T with Super+Shift", seq.key(T, true, 300, true), {cur()});
        expect("super+shift, holding: T up", seq.key(T, false, 320, true), {cur()});
        expect("super+shift, holding: Shift up goes on", seq.key(SHIFT, false, 400, true), {cur()});
        expect("super+shift, holding: F23 up swallowed", seq.key(F23, false, 401, true), {});
        expect("super+shift, holding: Super up goes on", seq.key(META, false, 402, true), {cur()});
    }

    void superShiftOneShot() {
        auto seq = make(eTarget::SUPER_SHIFT, false);
        expect("super+shift, one-shot: Super at once", seq.key(META, true, 100, true), {cur()});
        expect("super+shift, one-shot: Shift at once", seq.key(SHIFT, true, 101, true), {cur()});
        expect("super+shift, one-shot: trigger swallowed", seq.key(F23, true, 102, true), {});
        expect("super+shift, one-shot: F23 up swallowed", seq.key(F23, false, 103, true), {});
        expect("super+shift, one-shot: Shift up swallowed", seq.key(SHIFT, false, 103, true), {});
        expect("super+shift, one-shot: Super up swallowed", seq.key(META, false, 104, true), {});
        expect("super+shift, one-shot: a modifier doesn't end it", seq.key(CODE_LEFT_CTRL, true, 700, true), {cur()});
        expect("super+shift, one-shot: nor its release", seq.key(CODE_LEFT_CTRL, false, 750, true), {cur()});
        expect("super+shift, one-shot: T from another keyboard", seq.key(T, true, 900, false), {cur()});
        expect("super+shift, one-shot: T up lets go of both", seq.key(T, false, 950, false), {cur(), up(SHIFT, 950), up(META, 950)});
    }

    void realSuperThenT() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        expect("Super then T: Super held back", seq.key(META, true, 100, true), {});
        expectTrue("Super then T: holding back", seq.holdingBack());
        expect("Super then T: T flushes Super first", seq.key(T, true, 103, true), {down(META, 100), cur()});
        expectTrue("Super then T: nothing held back", !seq.holdingBack());
        expect("Super then T: T up", seq.key(T, false, 150, true), {cur()});
        expect("Super then T: Super up", seq.key(META, false, 200, true), {cur()});
    }

    void lateTrigger() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        seq.key(META, true, 100, true);
        seq.key(SHIFT, true, 101, true);
        expect("trigger past the window: a plain key, after the others", seq.key(F23, true, 150, true), {down(META, 100), down(SHIFT, 101), cur()});
    }

    void mouseFlush() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        seq.key(META, true, 100, true);
        expect("a click flushes Super", seq.mouseButton(true), {down(META, 100)});
        expect("a click: Super up after", seq.key(META, false, 300, true), {cur()});
    }

    void loneSuperTimesOut() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        seq.key(META, true, 100, true);
        expectTrue("lone Super: holding back", seq.holdingBack());
        expectTrue("lone Super: for the window", seq.window() == MIN_WINDOW_MS);
        expect("lone Super: the timer sends it", seq.timeout(300), {down(META, 100)});
        expectTrue("lone Super: no longer held", !seq.holdingBack());
        expect("lone Super: its release", seq.key(META, false, 400, true), {cur()});
        expect("lone Super: a second timeout is nothing", seq.timeout(500), {});
    }

    void otherKeyboardFlushes() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        seq.key(META, true, 100, true);
        expect("another keyboard's key flushes", seq.key(T, true, 101, false), {down(META, 100), cur()});
    }

    void releaseFlushes() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        seq.key(META, true, 100, true);
        expect("a quick Super tap goes on whole", seq.key(META, false, 104, true), {down(META, 100), cur()});
    }

    void plainF23() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        expect("F23 alone goes on", seq.key(F23, true, 100, true), {cur()});
        expect("and its release", seq.key(F23, false, 150, true), {cur()});
    }

    void secondTapCancels() {
        auto seq = make(eTarget::RIGHT_CTRL, false);
        tap(seq, "second tap", {down(CODE_RIGHT_CTRL, 102)});
        seq.key(F23, false, 103, true);
        seq.key(SHIFT, false, 103, true);
        seq.key(META, false, 104, true);
        expect("second tap: Super held back", seq.key(META, true, 500, true), {});
        expect("second tap: Shift held back", seq.key(SHIFT, true, 501, true), {});
        expect("second tap: takes Ctrl back", seq.key(F23, true, 502, true), {up(CODE_RIGHT_CTRL, 502)});
        expect("second tap: F23 up swallowed", seq.key(F23, false, 503, true), {});
        expect("second tap: Shift up swallowed", seq.key(SHIFT, false, 503, true), {});
        expect("second tap: Super up swallowed", seq.key(META, false, 504, true), {});
        expect("second tap: T is plain", seq.key(T, true, 900, true), {cur()});
        expect("second tap: T up lets nothing else go", seq.key(T, false, 950, true), {cur()});
    }

    void secondSuperShiftTapCancels() {
        auto seq = make(eTarget::SUPER_SHIFT, false);
        seq.key(META, true, 100, true);
        seq.key(SHIFT, true, 101, true);
        seq.key(F23, true, 102, true);
        seq.key(F23, false, 103, true);
        seq.key(SHIFT, false, 103, true);
        seq.key(META, false, 104, true);
        expect("second super+shift tap: Super held back, already down", seq.key(META, true, 500, true), {});
        expect("second super+shift tap: Shift held back", seq.key(SHIFT, true, 501, true), {});
        expect("second super+shift tap: lets both go", seq.key(F23, true, 502, true), {up(SHIFT, 502), up(META, 502)});
        expect("second super+shift tap: releases swallowed", seq.key(META, false, 504, true), {});
        expect("second super+shift tap: Esc is plain", seq.key(ESC, true, 900, true), {cur()});
    }

    void stopLetsGo() {
        auto held = make(eTarget::RIGHT_CTRL, true);
        held.key(META, true, 100, true);
        expect("stop flushes held keys", held.stop(200), {down(META, 100)});

        auto oneShot = make(eTarget::RIGHT_CTRL, false);
        tap(oneShot, "stop during a one-shot", {down(CODE_RIGHT_CTRL, 102)});
        expect("stop during a one-shot lets go of Ctrl", oneShot.stop(300), {up(CODE_RIGHT_CTRL, 300)});
        expectTrue("stop: the burst's releases are still owed", oneShot.takeOwed() == std::vector<uint32_t>{META, SHIFT, F23});
        expect("stop: once taken, they go on", oneShot.key(META, false, 301, true), {cur()});
    }

    void owedCarriedOver() {
        auto first = make(eTarget::RIGHT_CTRL, true);
        tap(first, "carried over", {down(CODE_RIGHT_CTRL, 102)});
        expect("carried over: the old setup lets go", first.stop(200), {up(CODE_RIGHT_CTRL, 200)});
        auto next = make(eTarget::SUPER_SHIFT, true);
        next.owe(first.takeOwed());
        expect("carried over: F23 up still swallowed", next.key(F23, false, 300, true), {});
        expect("carried over: Shift up still swallowed", next.key(SHIFT, false, 301, true), {});
        expect("carried over: Super up still swallowed", next.key(META, false, 302, true), {});
        expect("carried over: then keys are plain", next.key(T, true, 400, true), {cur()});
    }

    void clickEndsOneShot() {
        auto seq = make(eTarget::RIGHT_CTRL, false);
        tap(seq, "click", {down(CODE_RIGHT_CTRL, 102)});
        seq.key(F23, false, 103, true);
        seq.key(SHIFT, false, 103, true);
        seq.key(META, false, 104, true);
        expectTrue("click: the mouse matters during a one-shot", seq.wantsMouse());
        expect("click: a button press keeps Ctrl down", seq.mouseButton(true), {});
        expect("click: a timeout with the button down keeps it", seq.timeout(700), {});
        expect("click: before the release, nothing", seq.mouseButton(false), {});
        expect("click: after the release, Ctrl goes up", seq.afterMouseButton(800), {up(CODE_RIGHT_CTRL, 800)});
        expectTrue("click: then the mouse doesn't matter", !seq.wantsMouse() && !seq.wait());
        expect("click: a later release is nothing", seq.afterMouseButton(900), {});
    }

    void releaseOnlyDoesntEndOneShot() {
        auto seq = make(eTarget::RIGHT_CTRL, false);
        tap(seq, "stray release", {down(CODE_RIGHT_CTRL, 102)});
        seq.mouseButton(false);
        expect("stray release: a button let go that was down before keeps it", seq.afterMouseButton(500), {});
    }

    void oneShotTimesOut() {
        auto seq = make(eTarget::RIGHT_CTRL, false);
        tap(seq, "one-shot timeout", {down(CODE_RIGHT_CTRL, 102)});
        expectTrue("one-shot timeout: waits ONE_SHOT_MS", seq.wait() == ONE_SHOT_MS);
        expect("one-shot timeout: lets go", seq.timeout(5200), {up(CODE_RIGHT_CTRL, 5200)});
        expectTrue("one-shot timeout: nothing waits after", !seq.wait());

        auto held = make(eTarget::RIGHT_CTRL, false);
        tap(held, "one-shot timeout, key down", {down(CODE_RIGHT_CTRL, 102)});
        held.key(C, true, 300, true);
        expect("one-shot timeout, key down: kept while C is down", held.timeout(5300), {});
        expect("one-shot timeout, key down: C up still ends it", held.key(C, false, 9000, true), {cur(), up(CODE_RIGHT_CTRL, 9000)});
    }

    void holdsDownNames() {
        auto seq = make(eTarget::SUPER_SHIFT, false);
        seq.key(META, true, 100, true);
        seq.key(SHIFT, true, 101, true);
        seq.key(F23, true, 102, true);
        expectTrue("holdsDown: the one-shot's Super", seq.holdsDown(META));
        expectTrue("holdsDown: not Ctrl", !seq.holdsDown(CODE_RIGHT_CTRL));
    }

    void lostRelease() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        tap(seq, "lost release", {down(CODE_RIGHT_CTRL, 102)});
        seq.key(META, false, 200, true);
        seq.key(F23, false, 201, true);
        expect("a key pressed again owes no old release", seq.key(SHIFT, true, 5000, true), {cur()});
        expect("so its release goes on", seq.key(SHIFT, false, 5050, true), {cur()});
    }

    void windows() {
        expectTrue("window: 3 ms burst is the minimum", windowMs(3) == MIN_WINDOW_MS);
        expectTrue("window: twice a longer burst", windowMs(10) == 20);
        expectTrue("window: capped", windowMs(1'000'000) == 2000);
    }

} // namespace

int main() {
    rightCtrlHolding();
    rightCtrlHoldingOtherOrder();
    rightCtrlOneShot();
    superShiftHolding();
    superShiftOneShot();
    realSuperThenT();
    lateTrigger();
    mouseFlush();
    loneSuperTimesOut();
    otherKeyboardFlushes();
    releaseFlushes();
    plainF23();
    secondTapCancels();
    secondSuperShiftTapCancels();
    stopLetsGo();
    owedCarriedOver();
    clickEndsOneShot();
    releaseOnlyDoesntEndOneShot();
    oneShotTimesOut();
    holdsDownNames();
    lostRelease();
    windows();
    std::printf("%d checks, %d failed\n", g_checks, g_failures);
    return g_failures == 0 ? 0 : 1;
}
