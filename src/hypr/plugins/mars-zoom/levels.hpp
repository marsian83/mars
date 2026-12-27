// mars-zoom: which level a press leads to, and how fast a held key steps. No Hyprland here, so
// test/levels_test.cpp can check it.
#pragma once

#include <algorithm>
#include <chrono>
#include <optional>

namespace mars_zoom {

    inline constexpr float STEP          = 1.25F;
    inline constexpr float NOT_ZOOMED    = 1.F;
    inline constexpr float MOST          = 10.F;
    inline constexpr float COUNTS_AS_ONE = 1.1F;

    inline float levelIn(float now) {
        return std::max(now, std::min(now * STEP, MOST));
    }

    inline float levelOut(float now) {
        const float NEXT = std::min(now / STEP, MOST);
        return NEXT < COUNTS_AS_ONE ? NOT_ZOOMED : NEXT;
    }

    // Keys repeat at the rate chosen for typing, up to 100 a second: a held key would be at the most
    // before anyone could let go. The other way is taken at once.
    class CHeldSteps {
      public:
        using Time = std::chrono::steady_clock::time_point;
        static constexpr std::chrono::milliseconds APART{90};

        bool take(bool in, Time now) {
            if (m_last && m_last->in == in && now - m_last->at < APART)
                return false;
            m_last = SStep{in, now};
            return true;
        }

      private:
        struct SStep {
            bool in;
            Time at;
        };
        std::optional<SStep> m_last;
    };

}
