#include "arguments.h"

#include <cstdio>
#include <cstring>

using namespace Qt::StringLiterals;

namespace {

bool knownApp(const QString &name)
{
    return name.isEmpty() || name == u"settings" || name == u"files" || name == u"store"
           || name == u"calculator" || name == u"viewer";
}

}

void printUsage()
{
    std::fprintf(stderr, "usage: mars-ui [--profile dev|live] [--output NAME] [--bar-of CONNECTOR] "
                         "[--socket PATH] [--gallery] [--app settings|files|store|calculator|viewer]\n");
}

std::optional<Arguments> parseArguments(int argc, char **argv)
{
    Arguments parsed;
    parsed.shell.profile = qEnvironmentVariable(
        "MARS_UI_PROFILE", qEnvironmentVariable("MARS_CORE_PROFILE", u"live"_s));
    for (int i = 1; i < argc; ++i) {
        const char *name = argv[i];
        if (!std::strcmp(name, "--gallery")) {
            parsed.shell.gallery = true;
            continue;
        }
        if (!std::strcmp(name, "--daemon"))
            continue;
        if (i + 1 >= argc)
            return std::nullopt;
        const QString value = QString::fromLocal8Bit(argv[++i]);
        if (!std::strcmp(name, "--profile"))
            parsed.shell.profile = value;
        else if (!std::strcmp(name, "--output"))
            parsed.shell.output = value;
        else if (!std::strcmp(name, "--bar-of"))
            parsed.shell.barOf = value;
        else if (!std::strcmp(name, "--socket"))
            parsed.socket = value;
        else if (!std::strcmp(name, "--app"))
            parsed.app = value;
        else
            return std::nullopt;
    }
    if (parsed.shell.profile != u"dev" && parsed.shell.profile != u"live")
        return std::nullopt;
    if (!knownApp(parsed.app))
        return std::nullopt;
    return parsed;
}
