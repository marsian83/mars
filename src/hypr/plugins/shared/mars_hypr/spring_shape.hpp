// mars_hypr: a spring's shape from its response and damping: how far it overshoots, the damping for a wanted overshoot, and the fastest start that stays within a limit. Plain maths, shared with the shell.
#pragma once

#include <algorithm>
#include <cmath>
#include <numbers>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    struct SSpring {
        double w0   = 1;
        double zeta = 1;
    };

    inline SSpring springOf(double response, double dampingRatio) {
        return {
            .w0   = 2.0 * std::numbers::pi / std::max(response, 0.05),
            .zeta = std::max(dampingRatio, 0.1),
        };
    }

    inline double dampingForOvershoot(double fraction) {
        const double LOG = std::log(std::clamp(fraction, 0.005, 0.5));
        return -LOG / std::sqrt(std::numbers::pi * std::numbers::pi + LOG * LOG);
    }

    inline double overshoot(double remaining, double towardGoal, const SSpring& spring) {
        const double S0    = -remaining;
        const double V0    = towardGoal;
        const double W0    = spring.w0;
        const double GAMMA = spring.zeta * W0;

        if (spring.zeta < 1.0 - 1e-6) {
            const double WD = std::sqrt(W0 * W0 - GAMMA * GAMMA);
            const double K  = (GAMMA * V0 + W0 * W0 * S0) / WD;
            double       th = std::atan2(V0, K);
            if (th <= 0.0)
                th += std::numbers::pi;
            double peak = 0.0;
            for (const double THETA : {th, th + std::numbers::pi}) {
                const double T = THETA / WD;
                peak           = std::max(peak, std::exp(-GAMMA * T) * (S0 * std::cos(THETA) + (V0 + GAMMA * S0) / WD * std::sin(THETA)));
            }
            return peak;
        }

        if (spring.zeta <= 1.0 + 1e-6) {
            const double B = V0 + GAMMA * S0;
            if (B == 0.0)
                return 0.0;
            const double T = V0 / (GAMMA * B);
            return T > 0.0 ? std::max(0.0, std::exp(-GAMMA * T) * (S0 + B * T)) : 0.0;
        }

        const double ROOT = std::sqrt(GAMMA * GAMMA - W0 * W0);
        const double R1   = -GAMMA + ROOT;
        const double R2   = -GAMMA - ROOT;
        const double A    = (V0 - R2 * S0) / (R1 - R2);
        const double B    = S0 - A;
        if (A * R1 == 0.0)
            return 0.0;
        const double ARG = -B * R2 / (A * R1);
        if (ARG <= 1.0)
            return 0.0;
        const double T = std::log(ARG) / (R1 - R2);
        return std::max(0.0, A * std::exp(R1 * T) + B * std::exp(R2 * T));
    }

    inline double capSpeed(double remaining, double towardGoal, double limit, const SSpring& spring) {
        if (remaining < 0.5 || towardGoal <= 0.0 || overshoot(remaining, towardGoal, spring) <= limit)
            return towardGoal;

        double lo = 0.0, hi = towardGoal;
        for (int i = 0; i < 40; i++) {
            const double MID = (lo + hi) / 2.0;
            (overshoot(remaining, MID, spring) <= limit ? lo : hi) = MID;
        }
        return lo;
    }

}

#pragma GCC visibility pop
