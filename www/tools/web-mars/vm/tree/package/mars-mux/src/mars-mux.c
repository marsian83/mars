#define _GNU_SOURCE
#include <errno.h>
#include <linux/random.h>
#include <fcntl.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>

enum { kSessions = 64, kChunk = 4096, kTypedMost = 1 << 20 };

struct session {
    int master;
    pid_t child;
    char *typed;
    size_t typed_at;
    size_t typed_end;
};

static struct session sessions[kSessions];
static int link_fd;

static void write_all(int fd, const void *data, size_t size)
{
    const char *at = data;
    while (size > 0) {
        ssize_t done = write(fd, at, size);
        if (done < 0) {
            if (errno == EINTR || errno == EAGAIN)
                continue;
            return;
        }
        at += done;
        size -= (size_t)done;
    }
}

static void send_frame(char type, int id, const void *payload, size_t size)
{
    unsigned char head[4] = { (unsigned char)type, (unsigned char)id, (unsigned char)(size & 0xff), (unsigned char)(size >> 8) };
    write_all(link_fd, head, sizeof head);
    if (size > 0)
        write_all(link_fd, payload, size);
}

static void type_held(struct session *session)
{
    while (session->typed_at < session->typed_end) {
        ssize_t done = write(session->master, session->typed + session->typed_at, session->typed_end - session->typed_at);
        if (done > 0)
            session->typed_at += (size_t)done;
        else if (done == 0 || errno == EAGAIN)
            return;
        else if (errno != EINTR)
            break;
    }
    session->typed_at = session->typed_end = 0;
}

static void type_into(struct session *session, const char *text, size_t size)
{
    size_t held = session->typed_end - session->typed_at;
    size_t taken = size < kTypedMost - held ? size : kTypedMost - held;
    if (taken == 0)
        return;
    if (held > 0)
        memmove(session->typed, session->typed + session->typed_at, held);
    session->typed_at = 0;
    session->typed_end = held;
    char *grown = realloc(session->typed, held + taken);
    if (!grown)
        return;
    memcpy(grown + held, text, taken);
    session->typed = grown;
    session->typed_end += taken;
    type_held(session);
}

static void window_size(const char *text, struct winsize *size)
{
    unsigned cols = 80, rows = 24;
    sscanf(text, "%u %u", &cols, &rows);
    memset(size, 0, sizeof *size);
    size->ws_col = (unsigned short)cols;
    size->ws_row = (unsigned short)rows;
}

static void open_session(int id, const char *text)
{
    if (id < 0 || id >= kSessions || sessions[id].master >= 0)
        return;
    struct winsize size;
    window_size(text, &size);
    int master;
    pid_t child = forkpty(&master, NULL, NULL, &size);
    if (child < 0) {
        send_frame('X', id, "", 0);
        return;
    }
    if (child == 0) {
        setenv("TERM", "xterm-256color", 1);
        setenv("COLORTERM", "truecolor", 1);
        setenv("LANG", "C.UTF-8", 1);
        execl("/bin/login", "login", "-f", "visitor", (char *)NULL);
        _exit(127);
    }
    fcntl(master, F_SETFL, fcntl(master, F_GETFL) | O_NONBLOCK);
    sessions[id].master = master;
    sessions[id].child = child;
}

static void close_session(int id, int notify)
{
    if (sessions[id].master < 0)
        return;
    close(sessions[id].master);
    if (sessions[id].child > 0) {
        kill(sessions[id].child, SIGHUP);
        waitpid(sessions[id].child, NULL, WNOHANG);
    }
    free(sessions[id].typed);
    sessions[id] = (struct session){ .master = -1 };
    if (notify)
        send_frame('X', id, "", 0);
}

static void write_file(const char *payload, size_t size)
{
    const char *split = memchr(payload, '\0', size);
    if (!split)
        return;
    char path[256];
    size_t name = (size_t)(split - payload);
    if (name == 0 || name >= sizeof path)
        return;
    memcpy(path, payload, name);
    path[name] = '\0';
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0666);
    if (fd < 0)
        return;
    write_all(fd, split + 1, size - name - 1);
    fchmod(fd, 0666);
    close(fd);
}

static void seed_entropy(const char *payload, size_t size)
{
    struct {
        int entropy_count;
        int buf_size;
        unsigned char buf[256];
    } seed;
    if (size == 0 || size > sizeof seed.buf)
        return;
    seed.entropy_count = (int)(size * 8);
    seed.buf_size = (int)size;
    memcpy(seed.buf, payload, size);
    int fd = open("/dev/urandom", O_WRONLY);
    if (fd < 0)
        return;
    ioctl(fd, RNDADDENTROPY, &seed);
    close(fd);
}

static void handle(char type, int id, char *payload, size_t size)
{
    payload[size] = '\0';
    switch (type) {
    case 'O':
        open_session(id, payload);
        break;
    case 'D':
        if (id < kSessions && sessions[id].master >= 0)
            type_into(&sessions[id], payload, size);
        break;
    case 'R':
        if (id < kSessions && sessions[id].master >= 0) {
            struct winsize ws;
            window_size(payload, &ws);
            ioctl(sessions[id].master, TIOCSWINSZ, &ws);
        }
        break;
    case 'K':
        if (id < kSessions)
            close_session(id, 1);
        break;
    case 'T': {
        struct timeval now = { .tv_sec = (time_t)strtoll(payload, NULL, 10), .tv_usec = 0 };
        settimeofday(&now, NULL);
        break;
    }
    case 'W':
        write_file(payload, size);
        break;
    case 'E':
        seed_entropy(payload, size);
        break;
    default:
        break;
    }
}

int main(void)
{
    signal(SIGPIPE, SIG_IGN);
    signal(SIGCHLD, SIG_DFL);
    link_fd = STDIN_FILENO;
    struct termios raw;
    if (tcgetattr(link_fd, &raw) == 0) {
        cfmakeraw(&raw);
        tcsetattr(link_fd, TCSANOW, &raw);
    }
    for (int i = 0; i < kSessions; ++i)
        sessions[i].master = -1;
    mkdir("/run/mars", 0755);
    send_frame('H', 0, "", 0);

    static unsigned char inbox[65536 + 8];
    size_t held = 0;
    static char buffer[kChunk];
    static char payload[65536 + 1];

    for (;;) {
        struct pollfd fds[kSessions + 1];
        int ids[kSessions + 1];
        int count = 0;
        fds[count].fd = link_fd;
        fds[count].events = POLLIN;
        ids[count++] = -1;
        for (int i = 0; i < kSessions; ++i) {
            if (sessions[i].master < 0)
                continue;
            fds[count].fd = sessions[i].master;
            fds[count].events = sessions[i].typed_at < sessions[i].typed_end ? POLLIN | POLLOUT : POLLIN;
            ids[count++] = i;
        }
        if (poll(fds, (nfds_t)count, -1) < 0) {
            if (errno == EINTR)
                continue;
            return 1;
        }
        for (int k = 1; k < count; ++k) {
            int id = ids[k];
            if (fds[k].revents & POLLOUT)
                type_held(&sessions[id]);
            if (!(fds[k].revents & (POLLIN | POLLHUP | POLLERR)))
                continue;
            ssize_t got = read(sessions[id].master, buffer, sizeof buffer);
            if (got > 0)
                send_frame('D', id, buffer, (size_t)got);
            else if (got == 0 || (errno != EAGAIN && errno != EINTR))
                close_session(id, 1);
        }
        if (fds[0].revents & POLLIN) {
            ssize_t got = read(link_fd, inbox + held, sizeof inbox - held);
            if (got <= 0)
                continue;
            held += (size_t)got;
            size_t at = 0;
            while (held - at >= 4) {
                size_t size = inbox[at + 2] | (inbox[at + 3] << 8);
                if (held - at < 4 + size)
                    break;
                memcpy(payload, inbox + at + 4, size);
                handle((char)inbox[at], inbox[at + 1], payload, size);
                at += 4 + size;
            }
            memmove(inbox, inbox + at, held - at);
            held -= at;
        }
        while (waitpid(-1, NULL, WNOHANG) > 0) {
        }
    }
}
