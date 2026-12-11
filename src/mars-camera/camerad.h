#ifndef MARS_CAMERAD_H
#define MARS_CAMERAD_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>
#include <time.h>

#include <linux/videodev2.h>

#include "camera.h"

#define MOST_CAMERAS 16
#define MOST_LINKS 4
#define MOST_CLIENTS 32
#define MOST_LEFTOVERS 16
#define KEY_SIZE 128
#define NAME_SIZE 128
#define LABEL_SIZE 32
#define ENGINE_SIZE 16
#define SAID_SIZE 128
#define NODE_SIZE 64
#define SYSPATH_SIZE 512
#define DIR_SIZE 256
#define PREVIEW_DIR_SIZE (DIR_SIZE + sizeof("/preview"))
#define PREVIEW_FOLDER_SIZE (PREVIEW_DIR_SIZE + sizeof("/4294967295"))
#define PREVIEW_PATH_SIZE (PREVIEW_FOLDER_SIZE + sizeof("/socket"))
#define STREAM_PATH_SIZE (DIR_SIZE + sizeof("/mars-camera-stream"))
#define FILE_SIZE 640
#define LINE_SIZE 1024
#define MOST_UNSENT (256 << 10)
#define SNAPSHOT_SIZE (MOST_CAMERAS * 640 + MOST_CLIENTS * sizeof(",2147483647") + KEY_SIZE + 64)

#define STOP_GRACE_MS 1500
#define KILL_AFTER_MS 1500
#define RESTART_DELAY_MS 2000
#define RESTART_LONGEST_MS 60000
#define RAN_LONG_MS 30000
#define RETRY_MS 500
#define REMOVE_RETRY_MS 2000
#define BLACK_INTERVAL_MS 100
#define HELD_REWRITE_MS 33
#define KEYFRAME_ASK_MS 1000
#define CLIENT_USAGE_EVENT (V4L2_EVENT_PRIVATE_START + 0x08E00000 + 1)

#define LINK_PREFIX "link:"
#define BUILTIN_NAME "Built-in Camera"
#define LINK_MARK "Linked: "
#define LINK_NAME "Camera"
#define CAMERA_SELECTED_LINK "selected"
#define CAMERA_OFF_FILE "switched-off"

struct udev;
struct udev_monitor;
struct sd_login_monitor;

struct writer {
	pid_t pid;
	int said;
	int gate;
	int feed;
	char line[SAID_SIZE];
	size_t line_length;
	bool ready;
	bool announced;
	bool open;
	bool stopping;
	bool leaving;
	bool resting;
	bool needs_keyframe;
	struct timespec started;
	struct timespec keyframe_asked;
	char engine[ENGINE_SIZE];
	char *unsent;
	size_t unsent_length;
	size_t unsent_done;
};

struct camera {
	bool used;
	bool present;
	bool seen;
	enum kind kind;
	char key[KEY_SIZE];
	char name[NAME_SIZE];
	char label[LABEL_SIZE];
	char shown_name[LABEL_SIZE];
	char node[NODE_SIZE];
	char syspath[SYSPATH_SIZE];
	char conf_path[FILE_SIZE];
	bool effects;
	bool framing;
	char framing_said[ENGINE_SIZE];
	int number;
	int device;
	char device_path[NODE_SIZE];
	int open_tries;
	unsigned width;
	unsigned height;
	size_t frame_size;
	char *black;
	int held;
	char *held_frame;
	size_t held_size;
	bool held_valid;
	unsigned readers;
	int previews;
	struct writer w;
	int grace;
	int restart;
	int fill;
	int retry;
	int deadline;
	bool grace_armed;
	bool retry_armed;
	int backoff_ms;
	bool failed;
	int fill_interval;
	bool want_on;
	unsigned id;
	char preview_folder[PREVIEW_FOLDER_SIZE];
	char preview_path[PREVIEW_PATH_SIZE];
	bool preview_ready;
	uid_t let_in[MOST_CLIENTS];
	int let_in_count;
};

struct client {
	int fd;
	uid_t uid;
	pid_t pid;
	int64_t since_ms;
	char in[LINE_SIZE];
	size_t in_length;
	char *out;
	size_t out_length;
	size_t out_size;
	bool watching;
	bool closing;
	bool eof;
	bool dead;
	int preview;
	char preview_told[PREVIEW_PATH_SIZE];
};

struct leftover {
	int number;
	char label[LABEL_SIZE];
	char key[KEY_SIZE];
};

struct daemon {
	struct udev *udev;
	struct udev_monitor *udev_monitor;
	int udev_fd;
	int signals;
	int listener;
	int feed_listener;
	int feed;
	uid_t feed_uid;
	bool feed_broken;
	char *feed_out;
	size_t feed_out_length;
	size_t feed_out_size;
	struct sd_login_monitor *login;
	int login_fd;
	int leftover_timer;
	bool leftover_armed;
	bool off;
	bool off_told;
	bool restart_service;
	time_t started_at;
	char selected[KEY_SIZE];
	char selected_device[NODE_SIZE];
	struct camera cameras[MOST_CAMERAS];
	struct client clients[MOST_CLIENTS];
	struct leftover leftovers[MOST_LEFTOVERS];
	int leftover_count;
	unsigned next_id;
	char *inbox;
	size_t inbox_length;
	size_t inbox_size;
	char snapshot[SNAPSHOT_SIZE];
	char state_dir[DIR_SIZE];
	char runtime_dir[DIR_SIZE];
	char preview_dir[PREVIEW_DIR_SIZE];
	char stream_path[STREAM_PATH_SIZE];
};

void say(const char *format, ...) __attribute__((format(printf, 1, 2)));
long ms_since(const struct timespec *then);
void set_timer(int fd, int first_ms, int interval_ms);
bool drain_timer(int fd);
void clean_text(char *out, size_t size, const char *from);
bool clean_key(const char *key);

struct camera *find_camera(struct daemon *d, const char *key);
void scan_cameras(struct daemon *d);
struct camera *add_camera(struct daemon *d, enum kind kind, const char *key, const char *name, const char *node,
			  const char *syspath);
void lose_camera(struct daemon *d, struct camera *c);
void settle_camera(struct daemon *d, struct camera *c);
void retry_camera(struct daemon *d, struct camera *c);
void retry_pending(struct daemon *d);
void read_leftovers(struct daemon *d);
void remove_leftovers(struct daemon *d);
char *black_frame(size_t size);
bool make_held(struct camera *c);

void reconcile(struct daemon *d, struct camera *c);
void reconcile_all(struct daemon *d);
void stop_writer(struct camera *c);
void stop_all(struct daemon *d);
void on_said(struct daemon *d, struct camera *c);
void on_writer_exit(struct daemon *d, struct camera *c, int status);
void on_usage(struct daemon *d, struct camera *c);
void on_grace(struct daemon *d, struct camera *c);
void on_deadline(struct daemon *d, struct camera *c);
void on_restart(struct daemon *d, struct camera *c);
void write_fill(struct daemon *d, struct camera *c);
void flush_unsent(struct writer *w);
void forward_unit(struct daemon *d, struct camera *c, const uint8_t *unit, size_t length);
void ask_keyframe(struct daemon *d, struct camera *c);
void forget_held(struct camera *c);

void read_switch(struct daemon *d);
void read_selected(struct daemon *d);
void prune_confs(struct daemon *d);
bool set_off(struct daemon *d, bool off);
void read_switches(struct camera *c);
void make_conf(struct daemon *d, struct camera *c);
int open_listener(const char *path, int backlog);
bool peer_allowed(int fd, uid_t *uid, pid_t *pid);
void on_client_arrived(struct daemon *d);
void on_client(struct daemon *d, struct client *cl, short revents);
void notice(struct daemon *d, const char *format, ...) __attribute__((format(printf, 2, 3)));
void publish(struct daemon *d);
void end_previews(struct daemon *d, struct camera *c);
void preview_said(struct daemon *d, struct camera *c);
void preview_ended(struct daemon *d, struct camera *c);
void watch_logins(struct daemon *d);
void on_login(struct daemon *d);
bool drop_clients(struct daemon *d);
int client_wait_ms(const struct daemon *d);
void allow_preview(struct daemon *d, struct camera *c);

void on_feed_arrived(struct daemon *d);
void on_feed(struct daemon *d);
void flush_feed(struct daemon *d);
void drop_broken_feed(struct daemon *d);
void send_want(struct daemon *d, bool on, const char *key);
void send_keyframe(struct daemon *d, const char *key);

#endif
