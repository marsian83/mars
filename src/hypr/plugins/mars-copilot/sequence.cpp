// mars-copilot: the sequence, events in and steps out (sequence.hpp).
#include "sequence.hpp"

#include <algorithm>
#include <utility>

namespace mars_copilot {

    namespace {

        bool contains(const std::vector<uint32_t>& list, uint32_t code) {
            return std::ranges::find(list, code) != list.end();
        }

        bool erased(std::vector<uint32_t>& list, uint32_t code) {
            const auto IT = std::ranges::find(list, code);
            if (IT == list.end())
                return false;
            list.erase(IT);
            return true;
        }

        SStep current() {
            return {.current = true};
        }

        SStep keyStep(uint32_t code, bool pressed, uint32_t timeMs) {
            return {.current = false, .code = code, .pressed = pressed, .timeMs = timeMs};
        }

    } // namespace

    bool isModifier(uint32_t code) {
        switch (code) {
            case CODE_LEFT_CTRL:
            case CODE_RIGHT_CTRL:
            case CODE_LEFT_SHIFT:
            case CODE_RIGHT_SHIFT:
            case CODE_LEFT_ALT:
            case CODE_RIGHT_ALT:
            case CODE_LEFT_META:
            case CODE_RIGHT_META: return true;
            default: return false;
        }
    }

    std::vector<uint32_t> targetCodes(eTarget target) {
        switch (target) {
            case eTarget::SUPER: return {CODE_LEFT_META};
            case eTarget::SUPER_SHIFT: return {CODE_LEFT_META, CODE_LEFT_SHIFT};
            default: return {CODE_RIGHT_CTRL};
        }
    }

    uint32_t windowMs(uint32_t burstMs) {
        return std::max(2 * std::min(burstMs, MAX_BURST_MS), MIN_WINDOW_MS);
    }

    CSequence::CSequence(SSetup setup) : m_setup(std::move(setup)), m_target(targetCodes(m_setup.target)), m_window(windowMs(m_setup.burstMs)) {}

    std::vector<SStep> CSequence::key(uint32_t code, bool pressed, uint32_t timeMs, bool own) {
        if (own && !m_setup.press.empty())
            return pressed ? onPress(code, timeMs) : onRelease(code, timeMs);
        std::vector<SStep> out;
        flush(out);
        out.push_back(current());
        afterPassed(out, code, pressed, timeMs);
        return out;
    }

    // a one-shot isn't let go while the key or button that will end it is down
    std::vector<SStep> CSequence::timeout(uint32_t timeMs) {
        std::vector<SStep> out;
        if (!m_held.empty())
            flush(out);
        else if (m_phase == ePhase::ONE_SHOT && !m_oneShotKey && !m_oneShotButton)
            letGo(out, timeMs);
        return out;
    }

    std::vector<SStep> CSequence::mouseButton(bool pressed) {
        std::vector<SStep> out;
        flush(out);
        if (pressed && m_phase == ePhase::ONE_SHOT)
            m_oneShotButton = true;
        return out;
    }

    std::vector<SStep> CSequence::afterMouseButton(uint32_t timeMs) {
        std::vector<SStep> out;
        if (m_phase == ePhase::ONE_SHOT && m_oneShotButton)
            letGo(out, timeMs);
        return out;
    }

    std::vector<SStep> CSequence::stop(uint32_t timeMs) {
        std::vector<SStep> out;
        flush(out);
        letGo(out, timeMs);
        return out;
    }

    std::vector<uint32_t> CSequence::takeOwed() {
        return std::exchange(m_swallowUp, {});
    }

    void CSequence::owe(std::vector<uint32_t> codes) {
        m_swallowUp.insert(m_swallowUp.end(), codes.begin(), codes.end());
    }

    bool CSequence::holdingBack() const {
        return !m_held.empty();
    }

    std::optional<uint32_t> CSequence::wait() const {
        if (!m_held.empty())
            return m_window;
        if (m_phase == ePhase::ONE_SHOT)
            return ONE_SHOT_MS;
        return std::nullopt;
    }

    bool CSequence::wantsMouse() const {
        return !m_held.empty() || m_phase == ePhase::ONE_SHOT;
    }

    bool CSequence::holdsDown(uint32_t code) const {
        return contains(m_down, code);
    }

    uint32_t CSequence::window() const {
        return m_window;
    }

    const SSetup& CSequence::setup() const {
        return m_setup;
    }

    // A key of the sequence that is down by hand already doesn't arrive again, so it counts as come.
    std::vector<SStep> CSequence::onPress(uint32_t code, uint32_t timeMs) {
        std::vector<SStep> out;
        // a key pressed again was let go unseen (a VT switch): its old release is no longer owed
        erased(m_swallowUp, code);
        erased(m_arrived, code);
        auto at = place(code);
        if (m_matched > 0 && (!at || timeMs - m_lastMs > m_window)) {
            flush(out);
            at = place(code);
        }
        m_arrived.push_back(code);
        if (!at) {
            pass(out, code);
            afterPassed(out, code, true, timeMs);
            return out;
        }
        m_lastMs = timeMs;
        if (*at + 1 == m_setup.press.size()) {
            triggered(out, timeMs);
            return out;
        }
        if (passesAtOnce(code))
            pass(out, code);
        else
            m_held.push_back(keyStep(code, true, timeMs));
        m_matched = *at + 1;
        return out;
    }

    // any release ends a sequence in progress: the Copilot key sends every press before a release
    std::vector<SStep> CSequence::onRelease(uint32_t code, uint32_t timeMs) {
        std::vector<SStep> out;
        flush(out);
        erased(m_arrived, code);
        const bool SWALLOWED = erased(m_swallowUp, code);
        if (!SWALLOWED)
            out.push_back(current());
        if (m_phase == ePhase::HELD && endsHold(code))
            letGo(out, timeMs);
        else if (!SWALLOWED)
            afterPassed(out, code, false, timeMs);
        return out;
    }

    std::optional<size_t> CSequence::place(uint32_t code) const {
        const auto& PRESS = m_setup.press;
        for (size_t i = m_matched; i < PRESS.size(); ++i) {
            if (PRESS[i] == code)
                return i;
            if (!contains(m_arrived, PRESS[i]))
                return std::nullopt;
        }
        return std::nullopt;
    }

    // one the target holds down stays this plugin's, as in flush()
    void CSequence::pass(std::vector<SStep>& out, uint32_t code) {
        if (contains(m_down, code))
            m_swallowUp.push_back(code);
        else
            out.push_back(current());
    }

    // The whole sequence came: its keys that never went on are dropped, the target goes down. A
    // target key of the sequence that did go on becomes this plugin's, its release swallowed. A
    // second tap during a one-shot only takes the one-shot back.
    void CSequence::triggered(std::vector<SStep>& out, uint32_t timeMs) {
        for (const auto& held : m_held)
            m_swallowUp.push_back(held.code);
        m_swallowUp.push_back(m_setup.press.back());
        m_held.clear();
        m_matched = 0;
        if (m_phase == ePhase::ONE_SHOT) {
            letGo(out, timeMs);
            return;
        }
        if (m_phase == ePhase::HELD)
            letGo(out, timeMs);
        for (const auto CODE : m_target) {
            if (!wentOn(CODE))
                out.push_back(keyStep(CODE, true, timeMs));
            else if (contains(m_setup.press, CODE))
                m_swallowUp.push_back(CODE);
            else
                continue;
            m_down.push_back(CODE);
        }
        // a tap's own releases come at once, the hand's modifier among them: it stays for the next key
        for (const auto CODE : m_setup.press) {
            if (m_setup.holds || !wentOn(CODE))
                continue;
            m_swallowUp.push_back(CODE);
            m_down.push_back(CODE);
        }
        m_phase = m_setup.holds ? ePhase::HELD : ePhase::ONE_SHOT;
    }

    // Held-back presses go on in order. One the target already holds down stays this plugin's: its
    // release is swallowed, and the target's release lets go of it.
    void CSequence::flush(std::vector<SStep>& out) {
        for (const auto& held : m_held) {
            if (contains(m_down, held.code))
                m_swallowUp.push_back(held.code);
            else
                out.push_back(held);
        }
        m_held.clear();
        m_matched = 0;
    }

    // one the hand pressed as well, and the firmware doesn't send, is the hand's to let go
    void CSequence::letGo(std::vector<SStep>& out, uint32_t timeMs) {
        for (auto it = m_down.rbegin(); it != m_down.rend(); ++it)
            if (contains(m_setup.press, *it) || !erased(m_swallowUp, *it))
                out.push_back(keyStep(*it, false, timeMs));
        m_down.clear();
        m_phase = ePhase::IDLE;
        m_oneShotKey.reset();
        m_oneShotButton = false;
    }

    // a one-shot ends when the first non-modifier key pressed after it, on any keyboard, is let go
    // (or a mouse button: afterMouseButton)
    void CSequence::afterPassed(std::vector<SStep>& out, uint32_t code, bool pressed, uint32_t timeMs) {
        if (m_phase != ePhase::ONE_SHOT)
            return;
        if (pressed) {
            if (!m_oneShotKey && !isModifier(code))
                m_oneShotKey = code;
            return;
        }
        if (m_oneShotKey == code)
            letGo(out, timeMs);
    }

    // during a one-shot every key of the sequence is held back: the target may hold it down already
    bool CSequence::passesAtOnce(uint32_t code) const {
        return m_phase != ePhase::ONE_SHOT && contains(m_target, code);
    }

    // down on the keyboard, and Hyprland has it from there
    bool CSequence::wentOn(uint32_t code) const {
        return contains(m_arrived, code) && !contains(m_swallowUp, code);
    }

    // the trigger's release, or, should that one never come, the last release of the others
    bool CSequence::endsHold(uint32_t code) const {
        const auto& PRESS = m_setup.press;
        if (code == PRESS.back())
            return true;
        return contains(PRESS, code) && std::ranges::none_of(PRESS.begin(), PRESS.end() - 1, [this](uint32_t key) { return contains(m_arrived, key); });
    }

}
