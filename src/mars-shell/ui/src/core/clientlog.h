#pragma once

#include <QString>
#include <cstdio>

inline void coreLog(const QString &line)
{
    std::fprintf(stderr, "mars-ui: core: %s\n", qPrintable(line));
}
