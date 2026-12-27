// mars-copilot: unit tests for the sequence (each choice on a holding and a non-holding key, keys held
// back and flushed, one-shots ended by a key, a click or the timeout, owed releases carried over); make test.
#include "../sequence.hpp"

#include <algorithm>
#include <cstdio>
#include <string>
#include <tuple>
#include <utility>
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
        expect("right ctrl, holding: F23 up lets go of Ctrl", seq.key(F23, false, 400, true), {up(CODE_RIGHT_CTRL, 400)});
        expect("right ctrl, holding: Shift up swallowed", seq.key(SHIFT, false, 401, true), {});
        expect("right ctrl, holding: Super up swallowed", seq.key(META, false, 402, true), {});
        expect("right ctrl, holding: then keys are plain", seq.key(T, true, 500, true), {cur()});
    }

    void rightCtrlHoldingOtherOrder() {
        auto seq = make(eTarget::RIGHT_CTRL, true);
        tap(seq, "right ctrl, released Super first", {down(CODE_RIGHT_CTRL, 102)});
        expect("right ctrl, released Super first: Super up swallowed", seq.key(META, false, 400, true), {});
        expect("right ctrl, released Super first: F23 up lets go of Ctrl", seq.key(F23, false, 401, true), {up(CODE_RIGHT_CTRL, 401)});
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
        expect("super+shift, holding: Shift up swallowed", seq.key(SHIFT, false, 400, true), {});
        expect("super+shift, holding: F23 up lets go of both", seq.key(F23, false, 401, true), {up(SHIFT, 401), up(META, 401)});
        expect("super+shift, holding: Super up swallowed", seq.key(META, false, 402, true), {});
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

    // what the seat ends up with: every key event Hyprland goes on with, applied to a set of keys
    struct SSeat {
        CSequence             seq;
        std::vector<uint32_t> down = {};

        void key(uint32_t code, bool pressed, uint32_t ms) {
            for (const auto& step : seq.key(code, pressed, ms, true))
                apply(step.current ? code : step.code, step.current ? pressed : step.pressed);
        }

        void timeout(uint32_t ms) {
            for (const auto& step : seq.timeout(ms))
                apply(step.code, step.pressed);
        }

        void copilotDown(uint32_t ms, std::vector<uint32_t> heard = PRESS) {
            for (const auto code : heard)
                key(code, true, ms++);
        }

        void apply(uint32_t code, bool pressed) {
            std::erase(down, code);
            if (pressed)
                down.push_back(code);
            std::ranges::sort(down);
        }
    };

    void expectDown(const std::string& name, const SSeat& seat, std::vector<uint32_t> want) {
        std::ranges::sort(want);
        std::string got;
        for (const auto code : seat.down)
            got += std::to_string(code) + " ";
        expectTrue(name + " (down: " + got + ")", seat.down == want);
    }

    void superHolding() {
        auto seq = make(eTarget::SUPER, true);
        expect("super, holding: Super goes on at once", seq.key(META, true, 100, true), {cur()});
        expect("super, holding: Shift held back", seq.key(SHIFT, true, 101, true), {});
        expect("super, holding: trigger swallowed", seq.key(F23, true, 102, true), {});
        expect("super, holding: T with Super", seq.key(T, true, 300, true), {cur()});
        expect("super, holding: T up", seq.key(T, false, 320, true), {cur()});
        expect("super, holding: F23 up lets go of Super", seq.key(F23, false, 400, true), {up(META, 400)});
        expect("super, holding: Shift up swallowed", seq.key(SHIFT, false, 401, true), {});
        expect("super, holding: Super up swallowed", seq.key(META, false, 402, true), {});
        expect("super, holding: a later Super goes on", seq.key(META, true, 600, true), {cur()});
        expect("super, holding: and its release", seq.key(META, false, 650, true), {cur()});
    }

    void superOneShot() {
        auto seq = make(eTarget::SUPER, false);
        expect("super, one-shot: Super at once", seq.key(META, true, 100, true), {cur()});
        expect("super, one-shot: Shift held back", seq.key(SHIFT, true, 101, true), {});
        expect("super, one-shot: trigger swallowed", seq.key(F23, true, 102, true), {});
        expect("super, one-shot: F23 up swallowed", seq.key(F23, false, 103, true), {});
        expect("super, one-shot: Shift up swallowed", seq.key(SHIFT, false, 103, true), {});
        expect("super, one-shot: Super up swallowed", seq.key(META, false, 104, true), {});
        expect("super, one-shot: Left Shift by hand goes on", seq.key(SHIFT, true, 500, true), {cur()});
        expect("super, one-shot: T with both", seq.key(T, true, 700, true), {cur()});
        expect("super, one-shot: T up lets go of Super only", seq.key(T, false, 750, true), {cur(), up(META, 750)});
        expect("super, one-shot: Shift up is the hand's", seq.key(SHIFT, false, 800, true), {cur()});
    }

    // While the firmware holds Left Shift down the hand's press of it never arrives, only its
    // release, and some firmware then sends no Super release either.
    void handsLeftShiftWhileHeld() {
        for (const auto& [target, held] : {std::pair{eTarget::RIGHT_CTRL, std::vector<uint32_t>{CODE_RIGHT_CTRL}}, std::pair{eTarget::SUPER, std::vector<uint32_t>{META}},
                                           std::pair{eTarget::SUPER_SHIFT, std::vector<uint32_t>{META, SHIFT}}}) {
            const std::string NAME = "Left Shift let go while held, target " + std::to_string(int(target));
            SSeat             seat{make(target, true)};
            seat.copilotDown(100);
            seat.key(SHIFT, false, 500);
            expectDown(NAME + ": the target stays down", seat, held);
            seat.key(F23, false, 900);
            expectDown(NAME + ": F23 up lets go, with no Super release", seat, {});

            seat.copilotDown(2000, {SHIFT, F23});
            expectDown(NAME + ": the next press without its Super", seat, held);
            seat.key(F23, false, 2500);
            seat.key(SHIFT, false, 2501);
            seat.key(META, false, 2502);
            expectDown(NAME + ": and its release", seat, {});
            seat.key(META, true, 3000);
            seat.timeout(3010);
            expectDown(NAME + ": then Super is plain", seat, {META});
            seat.key(META, false, 3100);
            expectDown(NAME + ": and lets go", seat, {});
        }
    }

    void secondLeftShiftWhileHeld() {
        SSeat seat{make(eTarget::SUPER, true)};
        seat.copilotDown(100);
        seat.key(SHIFT, false, 500);
        seat.key(SHIFT, true, 700);
        seat.key(T, true, 800);
        expectDown("Left Shift again while held: it arrives now", seat, {META, SHIFT, T});
        seat.key(T, false, 850);
        seat.key(SHIFT, false, 900);
        expectDown("Left Shift again while held: let go", seat, {META});
        seat.key(F23, false, 1100);
        expectDown("Left Shift again while held: F23 up lets go of Super", seat, {});

        SSeat super{make(eTarget::SUPER, true)};
        super.copilotDown(100);
        super.key(META, false, 500);
        super.key(META, true, 700);
        super.key(META, false, 750);
        expectDown("Left Super by hand while held: the key still holds Super", super, {META});
        super.key(F23, false, 1100);
        super.key(SHIFT, false, 1101);
        expectDown("Left Super by hand while held: F23 up lets go", super, {});
    }

    void leftShiftFirst() {
        SSeat shift{make(eTarget::SUPER, true)};
        shift.key(SHIFT, true, 100);
        shift.copilotDown(500, {META, F23});
        expectDown("Left Shift first: Super and Shift", shift, {META, SHIFT});
        shift.key(T, true, 600);
        shift.key(T, false, 650);
        shift.key(F23, false, 700);
        expectDown("Left Shift first: F23 up lets go of Super", shift, {SHIFT});
        shift.key(SHIFT, false, 701);
        shift.key(META, false, 702);
        expectDown("Left Shift first: the firmware's Shift release is the only one there is", shift, {});

        SSeat up{make(eTarget::SUPER, true)};
        up.key(SHIFT, true, 100);
        up.copilotDown(500, {META, F23});
        up.key(SHIFT, false, 600);
        expectDown("Left Shift first, let go first: Super stays", up, {META});
        up.key(F23, false, 700);
        up.key(META, false, 701);
        expectDown("Left Shift first, let go first: all up", up, {});

        SSeat ctrl{make(eTarget::RIGHT_CTRL, true)};
        ctrl.key(SHIFT, true, 100);
        ctrl.copilotDown(500, {META, F23});
        expectDown("Left Shift first, right ctrl: Ctrl and Shift", ctrl, {CODE_RIGHT_CTRL, SHIFT});
        ctrl.key(F23, false, 700);
        ctrl.key(SHIFT, false, 701);
        ctrl.key(META, false, 702);
        expectDown("Left Shift first, right ctrl: all up", ctrl, {});
    }

    void otherModifierFirst() {
        SSeat super{make(eTarget::SUPER, true)};
        super.key(META, true, 100);
        super.copilotDown(500, {SHIFT, F23});
        expectDown("Left Super first: Super", super, {META});
        super.key(META, false, 600);
        expectDown("Left Super first, let go: the key still holds it", super, {META});
        super.key(F23, false, 700);
        super.key(SHIFT, false, 701);
        expectDown("Left Super first: all up", super, {});

        SSeat both{make(eTarget::SUPER, true)};
        both.key(META, true, 100);
        both.key(SHIFT, true, 200);
        both.key(T, true, 300);
        both.key(T, false, 350);
        both.key(F23, true, 500);
        expectDown("both first: Super and Shift, no F23", both, {META, SHIFT});
        both.key(F23, false, 700);
        both.key(SHIFT, false, 701);
        both.key(META, false, 702);
        expectDown("both first: all up", both, {});

        SSeat right{make(eTarget::SUPER, true)};
        right.key(CODE_RIGHT_SHIFT, true, 100);
        right.copilotDown(500);
        expectDown("Right Shift first: Super and Shift", right, {META, CODE_RIGHT_SHIFT});
        right.key(F23, false, 700);
        right.key(SHIFT, false, 701);
        right.key(META, false, 702);
        expectDown("Right Shift first: it stays, the hand's own", right, {CODE_RIGHT_SHIFT});
    }

    void modifierFirstOneShot() {
        for (const auto& [target, first, rest, held] :
             {std::tuple{eTarget::SUPER, SHIFT, std::vector<uint32_t>{META, F23}, std::vector<uint32_t>{META, SHIFT}},
              std::tuple{eTarget::RIGHT_CTRL, SHIFT, std::vector<uint32_t>{META, F23}, std::vector<uint32_t>{CODE_RIGHT_CTRL, SHIFT}},
              std::tuple{eTarget::RIGHT_CTRL, META, std::vector<uint32_t>{SHIFT, F23}, std::vector<uint32_t>{CODE_RIGHT_CTRL, META}}}) {
            const std::string NAME = "one-shot with " + std::to_string(first) + " first, target " + std::to_string(int(target));
            SSeat             seat{make(target, false)};
            seat.key(first, true, 100);
            seat.copilotDown(500, rest);
            seat.key(F23, false, 503);
            seat.key(SHIFT, false, 503);
            seat.key(META, false, 504);
            expectDown(NAME + ": both stay after the tap", seat, held);
            seat.key(T, true, 900);
            seat.key(T, false, 950);
            expectDown(NAME + ": let go after the next key", seat, {});
        }
    }

    void targetsOwnKeyByHand() {
        SSeat last{make(eTarget::RIGHT_CTRL, true)};
        last.copilotDown(100);
        last.key(CODE_RIGHT_CTRL, true, 200);
        last.key(F23, false, 300);
        last.key(SHIFT, false, 301);
        last.key(META, false, 302);
        expectDown("Right Ctrl by hand too, let go last: the hand still has it", last, {CODE_RIGHT_CTRL});
        last.key(CODE_RIGHT_CTRL, false, 400);
        expectDown("Right Ctrl by hand too, let go last: up", last, {});

        SSeat first{make(eTarget::RIGHT_CTRL, true)};
        first.copilotDown(100);
        first.key(CODE_RIGHT_CTRL, true, 200);
        first.key(CODE_RIGHT_CTRL, false, 300);
        expectDown("Right Ctrl by hand too, let go first: the key still has it", first, {CODE_RIGHT_CTRL});
        first.key(F23, false, 400);
        expectDown("Right Ctrl by hand too, let go first: up", first, {});
    }

    void triggerReleaseMissed() {
        for (const auto target : {eTarget::RIGHT_CTRL, eTarget::SUPER, eTarget::SUPER_SHIFT}) {
            const std::string NAME = "F23's release missed, target " + std::to_string(int(target));
            SSeat             seat{make(target, true)};
            seat.copilotDown(100);
            seat.key(SHIFT, false, 500);
            expectTrue(NAME + ": still held with one up", !seat.down.empty());
            seat.key(META, false, 501);
            expectDown(NAME + ": let go once the others are up", seat, {});
            seat.copilotDown(1000);
            expectTrue(NAME + ": works again", !seat.down.empty());
            seat.key(F23, false, 1500);
            seat.key(SHIFT, false, 1501);
            seat.key(META, false, 1502);
            expectDown(NAME + ": and lets go", seat, {});
        }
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
        expect("trigger past the window: Super and Shift go on as the hand's, then Ctrl", seq.key(F23, true, 150, true),
               {down(META, 100), down(SHIFT, 101), down(CODE_RIGHT_CTRL, 150)});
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
    superHolding();
    superOneShot();
    handsLeftShiftWhileHeld();
    secondLeftShiftWhileHeld();
    leftShiftFirst();
    otherModifierFirst();
    modifierFirstOneShot();
    targetsOwnKeyByHand();
    triggerReleaseMissed();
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
