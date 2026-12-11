#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <math.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/acl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <systemd/sd-login.h>
#include <time.h>
#include <unistd.h>

#include "camerad.h"

#define SEAT "seat0"
#define FILE_NAME_SIZE (NAME_MAX - (sizeof(".") - 1) - (sizeof(".new") - 1) + 1)
#define HASH_SUFFIX_SIZE 18
#define ACL_TEXT_SIZE (64 + MOST_CLIENTS * 24)
#define LINK_CONF_DAYS 30
#define MOST_LINK_CONFS 64
#define DAY_SECONDS (24 * 60 * 60)
#define FIRST_LINE_MS 5000
#define MOST_PER_USER 12

enum candidates { DEAD_ONLY, SAME_USER, NOT_ROOT };

static uint64_t text_hash(const char *text)
{
	uint64_t hash = 14695981039346656037ULL;
	for (const unsigned char *p = (const unsigned char *)text; *p; p++) {
		hash ^= *p;
		hash *= 1099511628211ULL;
	}
	return hash;
}

static void file_name(const char *key, char *name, size_t size)
{
	char full[KEY_SIZE * 3 + 1];
	size_t length = 0, fits = 0;
	const unsigned char *p = (const unsigned char *)key;
	for (; *p && length + 4 <= sizeof(full); p++) {
		bool plain = (*p >= 'a' && *p <= 'z') || (*p >= 'A' && *p <= 'Z') || (*p >= '0' && *p <= '9') ||
			     *p == '_' || *p == '-' || *p == ':' || *p == '@' || (*p == '.' && p != (const unsigned char *)key);
		if (plain)
			full[length++] = (char)*p;
		else
			length += (size_t)snprintf(full + length, sizeof(full) - length, "%%%02X", *p);
		if (length + HASH_SUFFIX_SIZE <= size)
			fits = length;
	}
	full[length] = '\0';
	if (!*p && length < size) {
		memcpy(name, full, length + 1);
		return;
	}
	snprintf(name, size, "%.*s#%016llx", (int)fits, full, (unsigned long long)text_hash(key));
}

static bool write_conf(const char *path, enum kind kind, const double *values)
{
	bool any = false;
	for (int k = 0; k < SETTING_COUNT && !any; k++)
		any = values[k] != setting_default(k, kind);
	if (!any)
		return unlink(path) == 0 || errno == ENOENT;
	char temporary[FILE_SIZE + 8];
	const char *slash = strrchr(path, '/');
	if (!slash)
		return false;
	snprintf(temporary, sizeof(temporary), "%.*s/.%s.new", (int)(slash - path), path, slash + 1);
	int fd = open(temporary, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, 0600);
	FILE *file = fd >= 0 ? fdopen(fd, "w") : NULL;
	if (!file) {
		if (fd >= 0)
			close(fd);
		return false;
	}
	for (int k = 0; k < SETTING_COUNT; k++)
		if (values[k] != setting_default(k, kind))
			fprintf(file, "%s = %g\n", settings[k].name, values[k]);
	if (fclose(file) != 0 || rename(temporary, path) < 0) {
		unlink(temporary);
		return false;
	}
	return true;
}

void read_switches(struct camera *c)
{
	double values[SETTING_COUNT];
	bool have[SETTING_COUNT];
	read_settings(c->conf_path, c->kind, values, have);
	c->effects = values[SETTING_EFFECTS] != 0;
	c->framing = values[SETTING_FRAMING] != 0;
}

void make_conf(struct daemon *d, struct camera *c)
{
	char name[FILE_NAME_SIZE];
	file_name(c->key, name, sizeof(name));
	snprintf(c->conf_path, sizeof(c->conf_path), "%s/conf/%s", d->state_dir, name);
	if (utimensat(AT_FDCWD, c->conf_path, NULL, AT_SYMLINK_NOFOLLOW) < 0 && errno != ENOENT)
		say("%s: %s: %s", c->key, c->conf_path, strerror(errno));
	read_switches(c);
}

static bool conf_in_use(const struct daemon *d, const char *name)
{
	for (int i = 0; i < MOST_CAMERAS; i++) {
		const struct camera *c = &d->cameras[i];
		const char *slash = strrchr(c->conf_path, '/');
		if (c->used && slash && strcmp(slash + 1, name) == 0)
			return true;
	}
	return false;
}

static int prune_round(struct daemon *d, int dir_fd, time_t now, char *oldest, size_t size)
{
	int fd = dup(dir_fd);
	DIR *dir = fd >= 0 ? fdopendir(fd) : NULL;
	if (!dir) {
		if (fd >= 0)
			close(fd);
		return 0;
	}
	rewinddir(dir);
	int count = 0;
	time_t oldest_time = 0;
	oldest[0] = '\0';
	struct dirent *entry;
	while ((entry = readdir(dir))) {
		const char *name = entry->d_name;
		struct stat st;
		bool temporary = name[0] == '.' && strcmp(name, ".") != 0 && strcmp(name, "..") != 0;
		if ((!temporary && strncmp(name, LINK_PREFIX, strlen(LINK_PREFIX)) != 0) ||
		    fstatat(dir_fd, name, &st, AT_SYMLINK_NOFOLLOW) < 0 || conf_in_use(d, name))
			continue;
		if (temporary || !S_ISREG(st.st_mode) || now - st.st_mtime > LINK_CONF_DAYS * DAY_SECONDS) {
			unlinkat(dir_fd, name, 0);
			continue;
		}
		count++;
		if (!oldest[0] || st.st_mtime < oldest_time) {
			oldest_time = st.st_mtime;
			snprintf(oldest, size, "%s", name);
		}
	}
	closedir(dir);
	return count;
}

void prune_confs(struct daemon *d)
{
	char path[FILE_SIZE], oldest[NAME_MAX + 1];
	snprintf(path, sizeof(path), "%s/conf", d->state_dir);
	int dir_fd = open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
	if (dir_fd < 0)
		return;
	time_t now = time(NULL);
	while (prune_round(d, dir_fd, now, oldest, sizeof(oldest)) > MOST_LINK_CONFS && oldest[0])
		unlinkat(dir_fd, oldest, 0);
	close(dir_fd);
}

static bool shown(const struct camera *c)
{
	return c->used && c->present && c->number >= 0;
}

static const struct camera *selected_camera(const struct daemon *d)
{
	const struct camera *builtin = NULL, *first = NULL;
	for (int i = 0; i < MOST_CAMERAS; i++) {
		const struct camera *c = &d->cameras[i];
		if (!shown(c))
			continue;
		if (d->selected[0] && strcmp(c->key, d->selected) == 0)
			return c;
		if (!builtin && c->kind == BUILTIN)
			builtin = c;
		if (!first)
			first = c;
	}
	return builtin ? builtin : first;
}

void read_selected(struct daemon *d)
{
	char path[FILE_SIZE];
	snprintf(path, sizeof(path), "%s/selected", d->state_dir);
	d->selected[0] = '\0';
	FILE *file = fopen(path, "re");
	if (!file)
		return;
	if (fgets(d->selected, sizeof(d->selected), file))
		d->selected[strcspn(d->selected, "\n")] = '\0';
	fclose(file);
	if (!clean_key(d->selected))
		d->selected[0] = '\0';
}

static bool save_selected(const struct daemon *d, const char *key)
{
	char path[FILE_SIZE], temporary[FILE_SIZE + 8];
	snprintf(path, sizeof(path), "%s/selected", d->state_dir);
	snprintf(temporary, sizeof(temporary), "%s.new", path);
	FILE *file = fopen(temporary, "we");
	if (!file)
		return false;
	fprintf(file, "%s\n", key);
	if (fclose(file) != 0 || rename(temporary, path) < 0) {
		unlink(temporary);
		return false;
	}
	return true;
}

void read_switch(struct daemon *d)
{
	char path[FILE_SIZE];
	snprintf(path, sizeof(path), "%s/off", d->state_dir);
	d->off = access(path, F_OK) == 0;
}

bool set_off(struct daemon *d, bool off)
{
	if (off == d->off)
		return true;
	char path[FILE_SIZE];
	snprintf(path, sizeof(path), "%s/off", d->state_dir);
	if (off) {
		int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0600);
		if (fd < 0)
			say("can't keep the switch through a restart: %s", strerror(errno));
		else
			close(fd);
	} else if (unlink(path) < 0 && errno != ENOENT) {
		say("can't switch on: %s", strerror(errno));
		return false;
	}
	d->off = off;
	if (!off) {
		for (int i = 0; i < MOST_CAMERAS; i++) {
			if (!d->cameras[i].used)
				continue;
			forget_held(&d->cameras[i]);
			d->cameras[i].w.resting = false;
			d->cameras[i].backoff_ms = RESTART_DELAY_MS;
		}
	}
	say("switched %s", off ? "off" : "on");
	notice(d, "%s", off ? "off" : "on");
	reconcile_all(d);
	return true;
}

int open_listener(const char *path, int backlog)
{
	struct sockaddr_un address = { .sun_family = AF_UNIX };
	if (strlen(path) >= sizeof(address.sun_path)) {
		errno = ENAMETOOLONG;
		return -1;
	}
	strcpy(address.sun_path, path);
	unlink(path);
	int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0);
	if (fd < 0)
		return -1;
	if (bind(fd, (struct sockaddr *)&address, sizeof(address)) < 0 || listen(fd, backlog) < 0) {
		int saved = errno;
		close(fd);
		errno = saved;
		return -1;
	}
	return fd;
}

static bool on_seat(uid_t uid)
{
	return uid == 0 || sd_uid_is_on_seat(uid, 1, SEAT) > 0;
}

bool peer_allowed(int fd, uid_t *uid, pid_t *pid)
{
	struct ucred peer;
	socklen_t length = sizeof(peer);
	if (getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &peer, &length) < 0 || length != sizeof(peer))
		return false;
	*uid = peer.uid;
	*pid = peer.pid;
	return on_seat(peer.uid);
}

void watch_logins(struct daemon *d)
{
	sd_login_monitor *monitor = NULL;
	if (sd_login_monitor_new(NULL, &monitor) < 0) {
		say("no login monitor: a connection outlives its user leaving the seat");
		return;
	}
	d->login = monitor;
	d->login_fd = sd_login_monitor_get_fd(monitor);
}

void on_login(struct daemon *d)
{
	sd_login_monitor_flush(d->login);
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0 || cl->dead || on_seat(cl->uid))
			continue;
		say("uid %u left the seat: its connection closes", (unsigned)cl->uid);
		cl->dead = true;
	}
	if (d->feed >= 0 && !d->feed_broken && !on_seat(d->feed_uid)) {
		say("feed: uid %u left the seat", (unsigned)d->feed_uid);
		d->feed_broken = true;
	}
	for (int i = 0; i < MOST_CAMERAS; i++)
		if (d->cameras[i].used && d->cameras[i].let_in_count > 0)
			allow_preview(d, &d->cameras[i]);
}

static int64_t now_ms(void)
{
	struct timespec now;
	clock_gettime(CLOCK_MONOTONIC, &now);
	return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static bool settled(const struct client *cl)
{
	return cl->watching || cl->preview >= 0;
}

static void client_send(struct client *cl, const char *text, size_t length)
{
	if (cl->fd < 0 || cl->dead || !length)
		return;
	if (cl->out_length == 0) {
		ssize_t sent = send(cl->fd, text, length, MSG_NOSIGNAL | MSG_DONTWAIT);
		if (sent < 0 && errno != EAGAIN && errno != EINTR) {
			cl->dead = true;
			return;
		}
		if (sent > 0) {
			text += sent;
			length -= (size_t)sent;
		}
		if (!length)
			return;
	}
	if (cl->out_length + length > MOST_UNSENT) {
		cl->dead = true;
		return;
	}
	if (cl->out_length + length > cl->out_size) {
		size_t size = cl->out_size ? cl->out_size : LINE_SIZE;
		while (size < cl->out_length + length)
			size *= 2;
		char *out = realloc(cl->out, size);
		if (!out) {
			cl->dead = true;
			return;
		}
		cl->out = out;
		cl->out_size = size;
	}
	memcpy(cl->out + cl->out_length, text, length);
	cl->out_length += length;
}

static void reply(struct client *cl, const char *format, ...) __attribute__((format(printf, 2, 3)));

static void reply(struct client *cl, const char *format, ...)
{
	char line[LINE_SIZE];
	va_list arguments;
	va_start(arguments, format);
	int length = vsnprintf(line, sizeof(line) - 1, format, arguments);
	va_end(arguments);
	if (length < 0)
		return;
	if ((size_t)length > sizeof(line) - 2)
		length = (int)sizeof(line) - 2;
	line[length++] = '\n';
	client_send(cl, line, (size_t)length);
}

void notice(struct daemon *d, const char *format, ...)
{
	char line[LINE_SIZE];
	int length = snprintf(line, sizeof(line), "notice\t");
	va_list arguments;
	va_start(arguments, format);
	int more = vsnprintf(line + length, sizeof(line) - (size_t)length - 1, format, arguments);
	va_end(arguments);
	if (more < 0)
		return;
	length += more;
	if ((size_t)length > sizeof(line) - 2)
		length = (int)sizeof(line) - 2;
	line[length++] = '\n';
	for (int i = 0; i < MOST_CLIENTS; i++)
		if (d->clients[i].fd >= 0 && d->clients[i].watching)
			client_send(&d->clients[i], line, (size_t)length);
}

static const char *framing_shown(const struct camera *c)
{
	if (!c->effects)
		return "off";
	if (strcmp(c->framing_said, CAMERA_FRAMING_UNAVAILABLE) == 0)
		return CAMERA_FRAMING_UNAVAILABLE;
	return c->framing ? "on" : "off";
}

static size_t write_viewers(const struct daemon *d, const struct camera *c, char *text, size_t size)
{
	int index = (int)(c - d->cameras);
	size_t length = 0;
	for (int i = 0; i < MOST_CLIENTS && length < size; i++) {
		const struct client *cl = &d->clients[i];
		if (cl->fd >= 0 && cl->preview == index)
			length += (size_t)snprintf(text + length, size - length, "%s%d", length ? "," : "", (int)cl->pid);
	}
	return length;
}

static void snapshot(const struct daemon *d, char *text, size_t size)
{
	size_t length = (size_t)snprintf(text, size, "off\t%d\n", d->off);
	const struct camera *selected = selected_camera(d);
	if (selected)
		length += (size_t)snprintf(text + length, size - length, "selected\t%s\n", selected->key);
	for (int i = 0; i < MOST_CAMERAS && length < size; i++) {
		const struct camera *c = &d->cameras[i];
		if (!shown(c))
			continue;
		bool live = c->w.pid > 0;
		const char *engine = live && c->w.engine[0] ? c->w.engine : c->failed ? "failed" : "none";
		length += (size_t)snprintf(text + length, size - length, "camera\t%s\t%s\t%s\t%s\t%d\t%u\t%d\t%s\t%s\t",
					   c->key, kind_name(c->kind), c->shown_name, c->device_path, live,
					   c->readers + (unsigned)c->previews, c->effects, engine, framing_shown(c));
		if (length < size)
			length += write_viewers(d, c, text + length, size - length);
		if (length < size)
			length += (size_t)snprintf(text + length, size - length, "\n");
	}
	if (length < size)
		snprintf(text + length, size - length, "end\n");
}

static void send_snapshot(const struct daemon *d, struct client *cl)
{
	char text[SNAPSHOT_SIZE];
	snapshot(d, text, sizeof(text));
	client_send(cl, text, strlen(text));
}

static int previewers(const struct daemon *d, const struct camera *c, uid_t *uids, int most)
{
	int index = (int)(c - d->cameras), count = 0;
	for (int i = 0; i < MOST_CLIENTS; i++) {
		const struct client *cl = &d->clients[i];
		if (cl->fd < 0 || cl->preview != index)
			continue;
		bool known = false;
		for (int k = 0; k < count && !known; k++)
			known = uids[k] == cl->uid;
		if (!known && count < most)
			uids[count++] = cl->uid;
	}
	return count;
}

static void set_acl(const char *path, acl_type_t type, const char *owner, const uid_t *uids, int count,
		    const char *access)
{
	char text[ACL_TEXT_SIZE];
	size_t length = (size_t)snprintf(text, sizeof(text), "u::%s,g::---,o::---", owner);
	for (int i = 0; i < count && length < sizeof(text); i++)
		length += (size_t)snprintf(text + length, sizeof(text) - length, ",u:%u:%s", (unsigned)uids[i], access);
	if (count && length < sizeof(text))
		snprintf(text + length, sizeof(text) - length, ",m::%s", access);
	acl_t acl = acl_from_text(text);
	if (!acl)
		return;
	if (acl_set_file(path, type, acl) < 0 && errno != ENOENT)
		say("%s: access list: %s", path, strerror(errno));
	acl_free(acl);
}

static bool has_uid(const uid_t *uids, int count, uid_t uid)
{
	for (int i = 0; i < count; i++)
		if (uids[i] == uid)
			return true;
	return false;
}

static void tell_gate(const struct camera *c, char what)
{
	ssize_t wrote = c->w.gate >= 0 ? write(c->w.gate, &what, 1) : 0;
	(void)wrote;
}

static bool follow_previewers(struct camera *c, const uid_t *uids, int count)
{
	bool left = false, lost_the_seat = false;
	for (int i = 0; i < c->let_in_count; i++) {
		if (has_uid(uids, count, c->let_in[i]))
			continue;
		left = true;
		lost_the_seat = lost_the_seat || !on_seat(c->let_in[i]);
	}
	bool streaming = c->w.pid > 0 && !c->w.stopping;
	if (lost_the_seat || (left && count > 0)) {
		if (streaming) {
			say("%s: a viewer left; its stream starts again so the preview ends", c->key);
			stop_writer(c);
		}
		c->let_in_count = 0;
	}
	for (int i = 0; i < count; i++)
		if (!has_uid(c->let_in, c->let_in_count, uids[i]) && c->let_in_count < MOST_CLIENTS)
			c->let_in[c->let_in_count++] = uids[i];
	return left;
}

void allow_preview(struct daemon *d, struct camera *c)
{
	if (!c->preview_folder[0])
		return;
	uid_t uids[MOST_CLIENTS];
	int count = previewers(d, c, uids, MOST_CLIENTS);
	bool left = follow_previewers(c, uids, count);
	set_acl(c->preview_folder, ACL_TYPE_ACCESS, "rwx", uids, count, "--x");
	set_acl(c->preview_folder, ACL_TYPE_DEFAULT, "rw-", uids, count, "rw-");
	if (!c->preview_ready || c->w.pid <= 0)
		return;
	set_acl(c->preview_path, ACL_TYPE_ACCESS, "rw-", uids, count, "rw-");
	tell_gate(c, CAMERA_GATE_SHARE);
	if (left && !c->w.stopping)
		tell_gate(c, CAMERA_GATE_HANG_UP);
}

static void share_preview(struct daemon *d, struct camera *c)
{
	allow_preview(d, c);
	if (!c->preview_ready)
		return;
	int index = (int)(c - d->cameras);
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0 || cl->preview != index || strcmp(cl->preview_told, c->preview_path) == 0)
			continue;
		snprintf(cl->preview_told, sizeof(cl->preview_told), "%s", c->preview_path);
		reply(cl, "preview\t%s", c->preview_path);
	}
}

void preview_said(struct daemon *d, struct camera *c)
{
	if (!c->preview_folder[0] || c->w.pid <= 0)
		return;
	c->preview_ready = true;
	share_preview(d, c);
}

void preview_ended(struct daemon *d, struct camera *c)
{
	c->preview_ready = false;
	if (c->preview_folder[0])
		unlink(c->preview_path);
	int index = (int)(c - d->cameras);
	for (int i = 0; i < MOST_CLIENTS; i++)
		if (d->clients[i].fd >= 0 && d->clients[i].preview == index)
			d->clients[i].preview_told[0] = '\0';
}

void end_previews(struct daemon *d, struct camera *c)
{
	int index = (int)(c - d->cameras);
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0 || cl->preview != index)
			continue;
		reply(cl, "err\tthe camera is gone");
		cl->preview = -1;
		cl->closing = true;
	}
	c->previews = 0;
	allow_preview(d, c);
}

static void do_preview(struct daemon *d, struct client *cl, const char *key)
{
	struct camera *c = find_camera(d, key);
	if (!c || !c->present) {
		reply(cl, "err\tno such camera");
		return;
	}
	if (!c->preview_folder[0]) {
		reply(cl, "err\tno preview for this camera");
		return;
	}
	if (cl->preview >= 0) {
		reply(cl, "err\talready previewing");
		return;
	}
	cl->preview = (int)(c - d->cameras);
	cl->preview_told[0] = '\0';
	c->previews++;
	allow_preview(d, c);
	reconcile(d, c);
	share_preview(d, c);
}

static void do_set(struct daemon *d, struct client *cl, char *fields)
{
	char *rest = fields;
	char *key = strsep(&rest, "\t");
	struct camera *c = find_camera(d, key);
	if (!c) {
		reply(cl, "err\tno such camera");
		return;
	}
	if (!rest || !rest[0]) {
		reply(cl, "err\tnothing to set");
		return;
	}
	double changes[SETTING_COUNT] = { 0 };
	bool changed[SETTING_COUNT] = { false };
	char *pair;
	while ((pair = strsep(&rest, "\t"))) {
		char *equals = strchr(pair, '=');
		if (!equals) {
			reply(cl, "err\tnot name=value: %.32s", pair);
			return;
		}
		*equals = '\0';
		int k = setting_index(pair);
		if (k < 0) {
			reply(cl, "err\tunknown setting: %.32s", pair);
			return;
		}
		const struct setting *s = &settings[k];
		char *end;
		errno = 0;
		double value = strtod(equals + 1, &end);
		if (end == equals + 1 || *end || errno || !isfinite(value) || value < s->lowest || value > s->highest ||
		    (s->whole && value != (double)(long)value)) {
			reply(cl, "err\t%s goes from %g to %g", s->name, s->lowest, s->highest);
			return;
		}
		changes[k] = value;
		changed[k] = true;
	}
	double values[SETTING_COUNT];
	bool have[SETTING_COUNT];
	read_settings(c->conf_path, c->kind, values, have);
	for (int k = 0; k < SETTING_COUNT; k++)
		if (changed[k])
			values[k] = changes[k];
	if (!write_conf(c->conf_path, c->kind, values)) {
		reply(cl, "err\tcan't save: %s", strerror(errno));
		return;
	}
	read_switches(c);
	reply(cl, "ok");
}

static void do_select(struct daemon *d, struct client *cl, const char *key)
{
	struct camera *c = find_camera(d, key);
	if (!c || !shown(c)) {
		reply(cl, "err\tno such camera");
		return;
	}
	if (strcmp(d->selected, c->key) != 0) {
		if (!save_selected(d, c->key)) {
			reply(cl, "err\tcan't save: %s", strerror(errno));
			return;
		}
		snprintf(d->selected, sizeof(d->selected), "%s", c->key);
	}
	reply(cl, "ok");
}

static void handle_line(struct daemon *d, struct client *cl, char *line)
{
	char *rest = line;
	char *verb = strsep(&rest, "\t");
	if (strcmp(verb, "watch") == 0 && !rest) {
		cl->watching = true;
		send_snapshot(d, cl);
	} else if (strcmp(verb, "state") == 0 && !rest) {
		send_snapshot(d, cl);
		cl->closing = true;
	} else if ((strcmp(verb, "off") == 0 || strcmp(verb, "on") == 0 || strcmp(verb, "toggle") == 0) && !rest) {
		bool off = verb[1] == 'f' || (verb[0] == 't' && !d->off);
		if (set_off(d, off))
			reply(cl, "ok\t%d", d->off);
		else
			reply(cl, "err\tcan't switch on");
	} else if (strcmp(verb, "set") == 0 && rest) {
		do_set(d, cl, rest);
	} else if (strcmp(verb, "preview") == 0 && rest) {
		do_preview(d, cl, rest);
	} else if (strcmp(verb, "select") == 0 && rest) {
		do_select(d, cl, rest);
	} else {
		reply(cl, "err\tunknown request");
	}
	if (!settled(cl))
		cl->closing = true;
}

static void close_client(struct daemon *d, struct client *cl)
{
	close(cl->fd);
	free(cl->out);
	int preview = cl->preview;
	*cl = (struct client){ .fd = -1, .preview = -1 };
	if (preview >= 0 && d->cameras[preview].used) {
		struct camera *c = &d->cameras[preview];
		c->previews--;
		allow_preview(d, c);
		reconcile(d, c);
	}
}

static struct client *victim(struct daemon *d, enum candidates candidates, uid_t uid)
{
	struct client *chosen = NULL;
	int chosen_rank = 0;
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0)
			continue;
		if (!cl->dead && (candidates == DEAD_ONLY || (candidates == SAME_USER && cl->uid != uid) ||
				  (candidates == NOT_ROOT && cl->uid == 0)))
			continue;
		int rank = cl->dead ? -1 : !settled(cl) ? 0 : cl->preview < 0 ? 1 : 2;
		if (!chosen || rank < chosen_rank || (rank == chosen_rank && cl->since_ms < chosen->since_ms)) {
			chosen = cl;
			chosen_rank = rank;
		}
	}
	return chosen;
}

static struct client *slot_for(struct daemon *d, uid_t uid)
{
	struct client *empty = NULL;
	int mine = 0;
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0)
			empty = empty ? empty : cl;
		else if (!cl->dead && cl->uid == uid)
			mine++;
	}
	struct client *cl = NULL;
	if (uid != 0 && mine >= MOST_PER_USER)
		cl = victim(d, SAME_USER, uid);
	else if (!empty)
		cl = victim(d, uid == 0 ? NOT_ROOT : DEAD_ONLY, uid);
	else
		return empty;
	if (cl)
		close_client(d, cl);
	return cl;
}

void on_client_arrived(struct daemon *d)
{
	int fd;
	while ((fd = accept4(d->listener, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK)) >= 0) {
		uid_t uid;
		pid_t pid;
		struct client *cl = peer_allowed(fd, &uid, &pid) ? slot_for(d, uid) : NULL;
		if (!cl) {
			close(fd);
			continue;
		}
		*cl = (struct client){ .fd = fd, .uid = uid, .pid = pid, .since_ms = now_ms(), .preview = -1 };
	}
}

static void flush_client(struct client *cl)
{
	size_t done = 0;
	while (done < cl->out_length) {
		ssize_t sent = send(cl->fd, cl->out + done, cl->out_length - done, MSG_NOSIGNAL | MSG_DONTWAIT);
		if (sent < 0 && errno == EINTR)
			continue;
		if (sent < 0 && errno == EAGAIN)
			break;
		if (sent <= 0) {
			cl->dead = true;
			return;
		}
		done += (size_t)sent;
	}
	memmove(cl->out, cl->out + done, cl->out_length - done);
	cl->out_length -= done;
}

static void stop_reading(struct client *cl)
{
	cl->in_length = 0;
	cl->eof = true;
	shutdown(cl->fd, SHUT_RD);
}

static void read_client(struct daemon *d, struct client *cl)
{
	for (;;) {
		if (cl->in_length == sizeof(cl->in)) {
			cl->dead = true;
			return;
		}
		ssize_t got = recv(cl->fd, cl->in + cl->in_length, sizeof(cl->in) - cl->in_length, MSG_DONTWAIT);
		if (got < 0 && errno == EINTR)
			continue;
		if (got < 0 && errno == EAGAIN)
			return;
		if (got < 0) {
			cl->dead = true;
			return;
		}
		if (got == 0 || cl->closing) {
			stop_reading(cl);
			return;
		}
		cl->in_length += (size_t)got;
		char *start = cl->in, *newline;
		while (!cl->closing && !cl->dead &&
		       (newline = memchr(start, '\n', (size_t)(cl->in + cl->in_length - start)))) {
			*newline = '\0';
			handle_line(d, cl, start);
			start = newline + 1;
		}
		size_t used = (size_t)(start - cl->in);
		memmove(cl->in, start, cl->in_length - used);
		cl->in_length -= used;
		if (cl->closing) {
			stop_reading(cl);
			return;
		}
	}
}

void on_client(struct daemon *d, struct client *cl, short revents)
{
	if (revents & POLLOUT)
		flush_client(cl);
	if (!cl->dead && !cl->eof && (revents & ~POLLOUT))
		read_client(d, cl);
}

bool drop_clients(struct daemon *d)
{
	bool dropped = false;
	int64_t now = now_ms();
	for (int i = 0; i < MOST_CLIENTS; i++) {
		struct client *cl = &d->clients[i];
		if (cl->fd < 0)
			continue;
		bool finished = (cl->closing || cl->eof) && cl->out_length == 0;
		bool late = !settled(cl) && now - cl->since_ms >= FIRST_LINE_MS;
		if (!cl->dead && !finished && !late)
			continue;
		close_client(d, cl);
		dropped = true;
	}
	return dropped;
}

int client_wait_ms(const struct daemon *d)
{
	int64_t now = now_ms(), soonest = -1;
	for (int i = 0; i < MOST_CLIENTS; i++) {
		const struct client *cl = &d->clients[i];
		if (cl->fd < 0 || settled(cl))
			continue;
		int64_t left = cl->since_ms + FIRST_LINE_MS - now;
		if (left < 0)
			left = 0;
		if (soonest < 0 || left < soonest)
			soonest = left;
	}
	return (int)soonest;
}

static void link_selected(struct daemon *d)
{
	const struct camera *selected = selected_camera(d);
	const char *device = selected ? selected->device_path : "";
	if (strcmp(device, d->selected_device) == 0)
		return;
	char path[FILE_SIZE], fresh[FILE_SIZE + 8];
	snprintf(path, sizeof(path), "%s/" CAMERA_SELECTED_LINK, d->runtime_dir);
	snprintf(fresh, sizeof(fresh), "%s.new", path);
	unlink(fresh);
	bool linked = device[0] ? symlink(device, fresh) == 0 && rename(fresh, path) == 0 : unlink(path) == 0;
	if (!linked) {
		say("%s: %s", path, strerror(errno));
		return;
	}
	snprintf(d->selected_device, sizeof(d->selected_device), "%s", device);
}

static void tell_off(struct daemon *d)
{
	if (d->off_told == d->off)
		return;
	char path[FILE_SIZE];
	snprintf(path, sizeof(path), "%s/" CAMERA_OFF_FILE, d->runtime_dir);
	if (d->off) {
		int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0600);
		if (fd < 0) {
			say("%s: %s", path, strerror(errno));
			return;
		}
		close(fd);
	} else if (unlink(path) < 0 && errno != ENOENT) {
		say("%s: %s", path, strerror(errno));
		return;
	}
	d->off_told = d->off;
}

void publish(struct daemon *d)
{
	link_selected(d);
	tell_off(d);
	char text[SNAPSHOT_SIZE];
	snapshot(d, text, sizeof(text));
	if (strcmp(text, d->snapshot) == 0)
		return;
	snprintf(d->snapshot, sizeof(d->snapshot), "%s", text);
	size_t length = strlen(text);
	for (int i = 0; i < MOST_CLIENTS; i++)
		if (d->clients[i].fd >= 0 && d->clients[i].watching)
			client_send(&d->clients[i], text, length);
}
