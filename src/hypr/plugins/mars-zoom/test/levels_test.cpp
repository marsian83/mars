#include "../levels.hpp"

#include <cmath>
#include <cstdio>

using namespace mars_zoom;

namespace {

    int g_wrong = 0;

    void check(const char* what, float got, float wanted) {
        if (std::abs(got - wanted) < 0.001F)
            return;
        std::printf("FAIL %s: %f, wanted %f\n", what, got, wanted);
        ++g_wrong;
    }

    int stepsWhileHeld(std::chrono::milliseconds repeat, std::chrono::milliseconds held) {
        CHeldSteps             steps;
        CHeldSteps::Time const START{};
        int                    taken = 0;
        for (auto at = std::chrono::milliseconds{0}; at < held; at += repeat)
            taken += steps.take(true, START + at);
        return taken;
    }

}

int main() {
    check("the first step", levelIn(1.F), 1.25F);
    check("the last step stops at the most", levelIn(9.F), 10.F);
    check("no further than the most", levelIn(10.F), 10.F);
    check("in after a deeper pinch stays", levelIn(40.F), 40.F);
    check("out after a deeper pinch comes back within the most", levelOut(40.F), 10.F);
    check("back to 1", levelOut(1.25F), 1.F);
    check("a hair over the first step goes back to 1 too", levelOut(1.251F), 1.F);
    check("out at 1 stays", levelOut(1.F), 1.F);

    float level = 1.F;
    int   in    = 0;
    for (; level < 10.F; ++in)
        level = levelIn(level);
    check("steps from 1x to 10x", float(in), 11.F);
    int out = 0;
    for (; level > 1.F; ++out)
        level = levelOut(level);
    check("steps from 10x to 1x", float(out), 10.F);

    using namespace std::chrono_literals;
    check("a key held a second, 40 repeats a second", float(stepsWhileHeld(25ms, 1s)), 10.F);
    check("a key held a second, 10 repeats a second", float(stepsWhileHeld(100ms, 1s)), 10.F);
    CHeldSteps             steps;
    CHeldSteps::Time const NOW{};
    check("the first press", steps.take(true, NOW), true);
    check("the other way at once", steps.take(false, NOW + 1ms), true);
    check("a repeat right after it", steps.take(false, NOW + 26ms), false);

    std::printf("%d wrong\n", g_wrong);
    return g_wrong == 0 ? 0 : 1;
}
