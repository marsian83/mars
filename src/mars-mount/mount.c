#include <gio/gio.h>
#include <gio/gunixinputstream.h>
#include <stdio.h>
#include <string.h>

typedef enum {
    ASKING_NOTHING,
    ASKING_PASSWORD,
    ASKING_QUESTION,
} Asking;

typedef struct {
    GMainLoop *loop;
    GMountOperation *operation;
    GFile *location;
    GDataInputStream *answers;
    GCancellable *stopping;
    Asking asking;
    guint choices;
    int exit_status;
} Mounting;

static void read_next_answer(Mounting *mounting);

static void say_escaped(GString *line, const char *text) {
    for (const char *at = text ? text : ""; *at; at++) {
        if (*at == '\\')
            g_string_append(line, "\\\\");
        else if (*at == '\t')
            g_string_append(line, "\\t");
        else if (*at == '\n')
            g_string_append(line, "\\n");
        else
            g_string_append_c(line, *at);
    }
}

static void say(const char *kind, const char *const *fields) {
    GString *line = g_string_new(kind);
    for (const char *const *field = fields; field && *field; field++) {
        g_string_append_c(line, '\t');
        say_escaped(line, *field);
    }
    g_string_append_c(line, '\n');
    fputs(line->str, stdout);
    fflush(stdout);
    g_string_free(line, TRUE);
}

static char *unescaped(const char *text) {
    GString *plain = g_string_new(NULL);
    for (const char *at = text; *at; at++) {
        if (*at != '\\' || !at[1]) {
            g_string_append_c(plain, *at);
            continue;
        }
        at++;
        g_string_append_c(plain, *at == 't' ? '\t' : *at == 'n' ? '\n' : *at);
    }
    return g_string_free(plain, FALSE);
}

static char **fields_of(const char *line) {
    char **fields = g_strsplit(line, "\t", -1);
    for (char **field = fields; *field; field++) {
        char *plain = unescaped(*field);
        g_free(*field);
        *field = plain;
    }
    return fields;
}

static GPasswordSave password_save(const char *kept) {
    if (g_strcmp0(kept, "session") == 0)
        return G_PASSWORD_SAVE_FOR_SESSION;
    if (g_strcmp0(kept, "forever") == 0)
        return G_PASSWORD_SAVE_PERMANENTLY;
    return G_PASSWORD_SAVE_NEVER;
}

static GMountOperationResult took_login(GMountOperation *operation, char **answer) {
    if (g_strcmp0(answer[0], "anonymous") == 0) {
        g_mount_operation_set_anonymous(operation, TRUE);
        return G_MOUNT_OPERATION_HANDLED;
    }
    if (g_strcmp0(answer[0], "login") != 0 || g_strv_length(answer) != 5)
        return G_MOUNT_OPERATION_ABORTED;
    g_mount_operation_set_anonymous(operation, FALSE);
    if (*answer[1])
        g_mount_operation_set_username(operation, answer[1]);
    if (*answer[2])
        g_mount_operation_set_domain(operation, answer[2]);
    g_mount_operation_set_password(operation, answer[3]);
    g_mount_operation_set_password_save(operation, password_save(answer[4]));
    return G_MOUNT_OPERATION_HANDLED;
}

static GMountOperationResult took_choice(Mounting *mounting, char **answer) {
    guint64 picked = 0;
    gboolean chosen = g_strcmp0(answer[0], "choice") == 0 && answer[1] &&
                      g_ascii_string_to_unsigned(answer[1], 10, 0, mounting->choices - 1, &picked,
                                                 NULL);
    if (!chosen)
        return G_MOUNT_OPERATION_ABORTED;
    g_mount_operation_set_choice(mounting->operation, (int)picked);
    return G_MOUNT_OPERATION_HANDLED;
}

static void reply(Mounting *mounting, GMountOperationResult result) {
    if (mounting->asking == ASKING_NOTHING)
        return;
    mounting->asking = ASKING_NOTHING;
    g_mount_operation_reply(mounting->operation, result);
}

static void stop(Mounting *mounting) {
    reply(mounting, G_MOUNT_OPERATION_ABORTED);
    g_cancellable_cancel(mounting->stopping);
}

static void take_answer(Mounting *mounting, const char *line) {
    char **answer = fields_of(line);
    if (g_strcmp0(answer[0], "cancel") == 0)
        stop(mounting);
    else if (mounting->asking == ASKING_PASSWORD)
        reply(mounting, took_login(mounting->operation, answer));
    else if (mounting->asking == ASKING_QUESTION)
        reply(mounting, took_choice(mounting, answer));
    g_strfreev(answer);
}

static void answer_read(GObject *source, GAsyncResult *result, gpointer data) {
    Mounting *mounting = data;
    char *line = g_data_input_stream_read_line_finish_utf8(G_DATA_INPUT_STREAM(source), result,
                                                           NULL, NULL);
    if (!line) {
        stop(mounting);
        return;
    }
    take_answer(mounting, line);
    g_free(line);
    read_next_answer(mounting);
}

static void read_next_answer(Mounting *mounting) {
    g_data_input_stream_read_line_async(mounting->answers, G_PRIORITY_DEFAULT, NULL, answer_read,
                                        mounting);
}

static char *password_flags(GAskPasswordFlags flags) {
    GPtrArray *names = g_ptr_array_new();
    if (flags & G_ASK_PASSWORD_NEED_USERNAME)
        g_ptr_array_add(names, "user");
    if (flags & G_ASK_PASSWORD_NEED_DOMAIN)
        g_ptr_array_add(names, "domain");
    if (flags & G_ASK_PASSWORD_NEED_PASSWORD)
        g_ptr_array_add(names, "password");
    if (flags & G_ASK_PASSWORD_ANONYMOUS_SUPPORTED)
        g_ptr_array_add(names, "anonymous");
    if (flags & G_ASK_PASSWORD_SAVING_SUPPORTED)
        g_ptr_array_add(names, "saving");
    g_ptr_array_add(names, NULL);
    char *joined = g_strjoinv(",", (char **)names->pdata);
    g_ptr_array_free(names, TRUE);
    return joined;
}

static void password_asked(GMountOperation *operation, const char *message,
                           const char *default_user, const char *default_domain,
                           GAskPasswordFlags flags, gpointer data) {
    Mounting *mounting = data;
    g_signal_stop_emission_by_name(operation, "ask-password");
    char *flag_names = password_flags(flags);
    const char *fields[] = {flag_names, default_user, default_domain, message, NULL};
    mounting->asking = ASKING_PASSWORD;
    say("password", fields);
    g_free(flag_names);
}

static void question_asked(GMountOperation *operation, const char *message, const char **choices,
                           gpointer data) {
    Mounting *mounting = data;
    g_signal_stop_emission_by_name(operation, "ask-question");
    mounting->choices = g_strv_length((char **)choices);
    if (mounting->choices == 0) {
        g_mount_operation_reply(operation, G_MOUNT_OPERATION_ABORTED);
        return;
    }
    GPtrArray *fields = g_ptr_array_new();
    g_ptr_array_add(fields, (gpointer)message);
    for (const char **choice = choices; *choice; choice++)
        g_ptr_array_add(fields, (gpointer)*choice);
    g_ptr_array_add(fields, NULL);
    mounting->asking = ASKING_QUESTION;
    say("question", (const char *const *)fields->pdata);
    g_ptr_array_free(fields, TRUE);
}

static void asking_aborted(GMountOperation *operation, gpointer data) {
    Mounting *mounting = data;
    (void)operation;
    mounting->asking = ASKING_NOTHING;
}

static const char *failure_code(const GError *error) {
    if (error->domain != G_IO_ERROR)
        return "failed";
    switch (error->code) {
    case G_IO_ERROR_FAILED_HANDLED:
    case G_IO_ERROR_CANCELLED:
        return "canceled";
    case G_IO_ERROR_PERMISSION_DENIED:
        return "denied";
    case G_IO_ERROR_NOT_FOUND:
    case G_IO_ERROR_HOST_NOT_FOUND:
    case G_IO_ERROR_HOST_UNREACHABLE:
    case G_IO_ERROR_NETWORK_UNREACHABLE:
    case G_IO_ERROR_CONNECTION_REFUSED:
        return "not_found";
    case G_IO_ERROR_NOT_SUPPORTED:
        return "unsupported";
    case G_IO_ERROR_TIMED_OUT:
        return "timeout";
    default:
        return "failed";
    }
}

static void say_failed(Mounting *mounting, const char *code, const char *message) {
    const char *fields[] = {code, message, NULL};
    say("failed", fields);
    mounting->exit_status = 1;
}

static void say_where(Mounting *mounting) {
    char *path = g_file_get_path(mounting->location);
    if (!path) {
        say_failed(mounting, "failed", "the share has no folder here (is gvfsd-fuse running?)");
        return;
    }
    const char *fields[] = {path, NULL};
    say("mounted", fields);
    g_free(path);
}

static void mounted(GObject *source, GAsyncResult *result, gpointer data) {
    Mounting *mounting = data;
    GError *error = NULL;
    gboolean done = g_file_mount_enclosing_volume_finish(G_FILE(source), result, &error);
    if (done || g_error_matches(error, G_IO_ERROR, G_IO_ERROR_ALREADY_MOUNTED))
        say_where(mounting);
    else
        say_failed(mounting, failure_code(error), error->message);
    g_clear_error(&error);
    g_main_loop_quit(mounting->loop);
}

int main(void) {
    Mounting mounting = {0};
    GInputStream *input = g_unix_input_stream_new(0, FALSE);
    mounting.answers = g_data_input_stream_new(input);
    g_object_unref(input);
    char *address = g_data_input_stream_read_line_utf8(mounting.answers, NULL, NULL, NULL);
    if (!address || !*address) {
        say_failed(&mounting, "failed", "no address on the first line");
        return mounting.exit_status;
    }
    mounting.location = g_file_new_for_uri(address);
    g_free(address);
    mounting.loop = g_main_loop_new(NULL, FALSE);
    mounting.stopping = g_cancellable_new();
    mounting.operation = g_mount_operation_new();
    g_signal_connect(mounting.operation, "ask-password", G_CALLBACK(password_asked), &mounting);
    g_signal_connect(mounting.operation, "ask-question", G_CALLBACK(question_asked), &mounting);
    g_signal_connect(mounting.operation, "aborted", G_CALLBACK(asking_aborted), &mounting);
    read_next_answer(&mounting);
    g_file_mount_enclosing_volume(mounting.location, G_MOUNT_MOUNT_NONE, mounting.operation,
                                  mounting.stopping, mounted, &mounting);
    g_main_loop_run(mounting.loop);
    return mounting.exit_status;
}
