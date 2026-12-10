// mars-capture: SO_PEERCRED's pid is whoever connected, even after it exited and the pid went to
// another process. SO_PEERPIDFD names that very process: its pid is read from the pidfd, its
// /proc stat after, and the pidfd is asked again so the stat can't be a newer process's.
#include "client_process.hpp"

#include <cstdlib>
#include <fstream>
#include <sstream>
#include <sys/socket.h>
#include <unistd.h>

#ifndef SO_PEERPIDFD
#define SO_PEERPIDFD 77
#endif

namespace mars_capture {

    namespace {

        constexpr int PARENT_FIELD     = 1;
        constexpr int START_TIME_FIELD = 19;

        pid_t pidOfPidfd(int pidfd) {
            std::ifstream info(std::format("/proc/self/fdinfo/{}", pidfd));
            std::string   line;
            while (std::getline(info, line)) {
                if (line.starts_with("Pid:"))
                    return static_cast<pid_t>(std::strtol(line.c_str() + 4, nullptr, 10));
            }
            return 0;
        }

        bool readStat(pid_t pid, SClientProcess& process) {
            std::ifstream file(std::format("/proc/{}/stat", pid));
            std::string   stat((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
            const auto    nameEnd = stat.rfind(')');
            if (nameEnd == std::string::npos)
                return false;
            std::istringstream fields(stat.substr(nameEnd + 1));
            std::string        field;
            for (int i = 0; fields >> field; ++i) {
                if (i == PARENT_FIELD)
                    process.parent = static_cast<pid_t>(std::strtol(field.c_str(), nullptr, 10));
                if (i == START_TIME_FIELD) {
                    process.started = std::strtoull(field.c_str(), nullptr, 10);
                    return process.started > 0;
                }
            }
            return false;
        }

        struct SClosedAfter {
            int fd;
            ~SClosedAfter() {
                close(fd);
            }
        };

    }

    SClientProcess processOf(wl_client* client) {
        if (!client)
            return {};
        int       pidfd  = -1;
        socklen_t length = sizeof(pidfd);
        if (getsockopt(wl_client_get_fd(client), SOL_SOCKET, SO_PEERPIDFD, &pidfd, &length) != 0 || pidfd < 0)
            return {};
        const SClosedAfter closed{pidfd};
        SClientProcess     process;
        const pid_t        pid = pidOfPidfd(pidfd);
        if (pid > 0 && readStat(pid, process) && pidOfPidfd(pidfd) == pid) {
            process.pid = pid;
            return process;
        }
        return {};
    }

}
