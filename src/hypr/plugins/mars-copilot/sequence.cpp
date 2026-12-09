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
        if (target == eTarget::SUPER_SHIFT)
            return {CODE_LEFT_META, CODE_LEFT_SHIFT};
        return {CODE_RIGHT_CTRL};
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

    std::vector<SStep> CSequence::onPress(uint32_t code, uint32_t timeMs) {
        std::vector<SStep> out;
        // a key pressed again was let go unseen (a VT switch): its old release is no longer owed
        erased(m_swallowUp, code);
        const auto& PRESS   = m_setup.press;
        const bool  IN_TIME = timeMs - m_lastMs <= m_window;
        if (m_matched > 0 && (code != PRESS[m_matched] || !IN_TIME))
            flush(out);
        if (code != PRESS[m_matched]) {
            out.push_back(current());
            afterPassed(out, code, true, timeMs);
            return out;
        }
        m_lastMs = timeMs;
        if (m_matched + 1 == PRESS.size()) {
            triggered(out, timeMs);
            return out;
        }
        if (passesAtOnce(code)) {
            out.push_back(current());
            m_passed.push_back(code);
        } else
            m_held.push_back(keyStep(code, true, timeMs));
        ++m_matched;
        return out;
    }

    // any release ends a sequence in progress: the Copilot key sends every press before a release
    std::vector<SStep> CSequence::onRelease(uint32_t code, uint32_t timeMs) {
        std::vector<SStep> out;
        flush(out);
        const bool SWALLOWED = erased(m_swallowUp, code);
        if (!SWALLOWED)
            out.push_back(current());
        if (m_phase == ePhase::HELD && contains(m_setup.press, code))
            letGo(out, timeMs);
        else if (!SWALLOWED)
            afterPassed(out, code, false, timeMs);
        return out;
    }

    // The whole sequence came: its keys that never went on are dropped, the target goes down. A
    // second tap during a one-shot only takes the one-shot back.
    void CSequence::triggered(std::vector<SStep>& out, uint32_t timeMs) {
        for (const auto& held : m_held)
            m_swallowUp.push_back(held.code);
        m_swallowUp.push_back(m_setup.press.back());
        m_held.clear();
        m_matched = 0;
        if (m_phase == ePhase::ONE_SHOT) {
            letGo(out, timeMs);
            m_passed.clear();
            return;
        }
        if (m_phase == ePhase::HELD)
            letGo(out, timeMs);
        for (const auto CODE : m_target) {
            if (contains(m_passed, CODE))
                continue;
            out.push_back(keyStep(CODE, true, timeMs));
            m_down.push_back(CODE);
        }
        if (m_setup.holds)
            m_phase = ePhase::HELD;
        else {
            // the firmware lets go of the target's own keys at once too: they stay down, as this plugin's
            for (const auto CODE : m_passed) {
                m_down.push_back(CODE);
                m_swallowUp.push_back(CODE);
            }
            m_phase = ePhase::ONE_SHOT;
        }
        m_passed.clear();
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
        m_passed.clear();
        m_matched = 0;
    }

    void CSequence::letGo(std::vector<SStep>& out, uint32_t timeMs) {
        for (auto it = m_down.rbegin(); it != m_down.rend(); ++it)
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

}
