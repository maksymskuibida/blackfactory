/* Gives git, `date` and a release build of the engine a fixed clock, so that two runs write the same times and commits.
 * And numbers everything that `bf` does to the disk, writes the list down, and ends the program before a chosen one.
 *
 * Loaded into the programs with LD_PRELOAD (Linux with glibc only); common.py builds it.
 *   BF_TEST_NOW    the seconds that they read from the clock. A test build of the engine reads the variable itself
 *   BF_TEST_CLOCK  a file that counts the calls of `bf`: each one is a second later than the one before. What a call
 *                  starts reads the clock of that call
 *   BF_KILL_TRACE  a file that gets one line for each step: a file opened for writing, written, cut, renamed, removed,
 *                  a folder made or removed, a program started (its arguments with the byte 0x1f between them),
 *                  `sync` for a file or a folder that the disk has to keep, `lock` and `unlock` where a lock is asked for and let go
 *   BF_KILL_AT     the number of the step before which the program is killed. What it wrote stays, as after a kill. It
 *                  is no loss of power, after which what was not synced may be gone: for that the trace has `sync`
 *   BF_KILL_ASKS_ONCE  a file. When it is set, a question to git is no step when this program asked the same one before,
 *                  word for word, in the same folder, and it is on the closed list of `fixed_question`. The file gets one
 *                  line with the kind of the question for each step that is ignored so
 *   BF_OPENS       a file that gets one line for each file that `bf` opens below the folder BF_OPENS_BELOW, also to read it
 * Only the first `bf` counts: the programs it starts, and what they start, run as ever.
 */
#define _GNU_SOURCE
#include <ctype.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static time_t fixed_now = 0;
static int on = 0, trace_fd = -1;
static long steps = 0, kill_at = -1;
static unsigned char ours[4096]; /* the descriptors that were opened for writing */
static unsigned char held[4096]; /* the descriptors that hold a lock */

/* The seconds that this program reads from the clock. */
static time_t the_clock(int is_bf) {
    const char *base = getenv("BF_TEST_NOW"), *file = getenv("BF_TEST_CLOCK");
    if (!base) return 0;
    time_t now = atol(base);
    if (!file || getenv("BF_CLOCK_SET")) return now;
    int fd = open(file, O_RDWR | O_CREAT | O_CLOEXEC, 0644);
    if (fd < 0) return now;
    flock(fd, LOCK_EX);
    char text[32] = "";
    if (pread(fd, text, sizeof text - 1, 0) < 0) text[0] = 0;
    now += atol(text) + is_bf;
    if (is_bf) {
        int n = snprintf(text, sizeof text, "%ld", (long)(now - atol(base)));
        if (pwrite(fd, text, n, 0) != n) now = atol(base);
        snprintf(text, sizeof text, "%ld", (long)now);
        setenv("BF_TEST_NOW", text, 1);
        setenv("BF_CLOCK_SET", "1", 1);
    }
    close(fd);
    return now;
}

__attribute__((constructor)) static void start(void) {
    char exe[4096];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (n <= 0) return;
    exe[n] = 0;
    const char *name = strrchr(exe, '/');
    if (!name) return;
    int is_bf = !strcmp(name + 1, "bf");
    if (is_bf || !strncmp(name + 1, "git", 3) || !strcmp(name + 1, "date")) fixed_now = the_clock(is_bf);
    if (!is_bf || getenv("BF_KILL_OFF")) return;
    if (!getenv("BF_KILL_AT") && !getenv("BF_KILL_TRACE")) return;
    if (getenv("BF_KILL_AT")) kill_at = atol(getenv("BF_KILL_AT"));
    if (getenv("BF_KILL_TRACE"))
        trace_fd = syscall(SYS_openat, AT_FDCWD, getenv("BF_KILL_TRACE"), O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    setenv("BF_KILL_OFF", "1", 1);
    on = 1;
}

static char *setting_asked = 0; /* the words of the last question for the person's ignore file */

static void step(const char *what, const char *one, const char *two) {
    if (!on) return;
    if (strcmp(what, "start")) setting_asked = 0;
    long now = __sync_add_and_fetch(&steps, 1);
    if (now == kill_at) kill(getpid(), SIGKILL);
    if (trace_fd >= 0) {
        char line[8192];
        int n = snprintf(line, sizeof line, "%s %s %s\n", what, one ? one : "", two ? two : "");
        if (n >= (int)sizeof line) n = sizeof line - 1;
        /* The number of this process stands in the names of files that it alone uses, and no run repeats it. */
        char pid[16];
        int len = snprintf(pid, sizeof pid, "%d", (int)getpid());
        for (char *at = line; (at = strstr(at, pid)); at += len) {
            /* Inside a seal or an id the same digits are no number of a process. */
            int alone = !(at > line && isxdigit((unsigned char)at[-1])) && !isxdigit((unsigned char)at[len]);
            if (alone) memset(at, 'P', len);
        }
        syscall(SYS_write, trace_fd, line, n);
    }
}

#define REAL(name) ((__typeof__(&name))dlsym(RTLD_NEXT, #name))
#define WRITES(flags) ((flags) & (O_WRONLY | O_RDWR | O_CREAT | O_TRUNC))

time_t time(time_t *t) {
    time_t now = fixed_now ? fixed_now : REAL(time)(0);
    if (t) *t = now;
    return now;
}
int gettimeofday(struct timeval *restrict t, void *restrict z) {
    int r = REAL(gettimeofday)(t, z);
    if (fixed_now) *t = (struct timeval){fixed_now, 0};
    return r;
}
int clock_gettime(clockid_t c, struct timespec *t) {
    int r = REAL(clock_gettime)(c, t);
    if (fixed_now && c == CLOCK_REALTIME) {
        /* The parts of the second still go on, slowly, because some files are put in order by them. */
        struct timespec m;
        REAL(clock_gettime)(CLOCK_MONOTONIC, &m);
        *t = (struct timespec){fixed_now, (m.tv_sec % 900) * 1000000L + m.tv_nsec / 1000};
    }
    return r;
}

/* A lock file and a device are opened for writing and hold nothing. */
static int counts(const char *path, int flags) {
    size_t n = strlen(path);
    return WRITES(flags) && strncmp(path, "/dev/", 5) && !(n > 5 && !strcmp(path + n - 5, ".lock"));
}

static void note_open(const char *path) {
    static int is_bf = -1;
    const char *file = getenv("BF_OPENS"), *below = getenv("BF_OPENS_BELOW");
    if (!file || !below || strncmp(path, below, strlen(below))) return;
    if (is_bf < 0) {
        char exe[4096];
        ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
        exe[n > 0 ? n : 0] = 0;
        const char *name = strrchr(exe, '/');
        is_bf = name && !strcmp(name, "/bf");
    }
    if (!is_bf) return;
    int fd = syscall(SYS_openat, AT_FDCWD, file, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    if (fd < 0 || syscall(SYS_write, fd, "open\n", 5) != 5) abort();
    syscall(SYS_close, fd);
}

static int opened(int fd, const char *path, int flags) {
    if (fd >= 0 && fd < (int)sizeof ours) ours[fd] = on && counts(path, flags);
    return fd;
}

#define OPEN(name)                                                                  \
    int name(const char *path, int flags, ...) {                                    \
        va_list a; va_start(a, flags); int mode = va_arg(a, int); va_end(a);        \
        if (counts(path, flags)) step("open", path, 0);                             \
        note_open(path);                                                            \
        return opened(REAL(name)(path, flags, mode), path, flags);                  \
    }
#define OPENAT(name)                                                                \
    int name(int dir, const char *path, int flags, ...) {                           \
        va_list a; va_start(a, flags); int mode = va_arg(a, int); va_end(a);        \
        if (counts(path, flags)) step("open", path, 0);                             \
        note_open(path);                                                            \
        return opened(REAL(name)(dir, path, flags, mode), path, flags);             \
    }
OPEN(open)
OPEN(open64)
OPENAT(openat)
OPENAT(openat64)

static void on_fd(const char *what, int fd) {
    if (!on || fd < 0 || fd >= (int)sizeof ours || !ours[fd]) return;
    char link[64], path[4096];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    path[n > 0 ? n : 0] = 0;
    step(what, path, 0);
}

ssize_t write(int fd, const void *b, size_t n) { on_fd("write", fd); return REAL(write)(fd, b, n); }
int ftruncate(int fd, off_t n) { on_fd("cut", fd); return REAL(ftruncate)(fd, n); }
int ftruncate64(int fd, off64_t n) { on_fd("cut", fd); return REAL(ftruncate64)(fd, n); }
ssize_t copy_file_range(int in, off64_t *a, int out, off64_t *b, size_t n, unsigned f) {
    on_fd("write", out);
    return REAL(copy_file_range)(in, a, out, b, n, f);
}
int rename(const char *a, const char *b) { step("rename", a, b); return REAL(rename)(a, b); }
int unlink(const char *a) { step("remove", a, 0); return REAL(unlink)(a); }
int unlinkat(int d, const char *a, int f) { step("remove", a, 0); return REAL(unlinkat)(d, a, f); }
int rmdir(const char *a) { step("rmdir", a, 0); return REAL(rmdir)(a); }
int mkdir(const char *a, mode_t m) {
    if (access(a, F_OK)) step("mkdir", a, 0);
    return REAL(mkdir)(a, m);
}
int symlink(const char *a, const char *b) { step("symlink", a, b); return REAL(symlink)(a, b); }
int linkat(int d, const char *a, int e, const char *b, int f) { step("link", a, b); return REAL(linkat)(d, a, e, b, f); }

static void on_any_fd(const char *what, int fd) {
    if (!on) return;
    char link[64], path[4096];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    path[n > 0 ? n : 0] = 0;
    step(what, path, 0);
}
int fsync(int fd) { on_any_fd("sync", fd); return REAL(fsync)(fd); }
int fdatasync(int fd) { on_any_fd("sync", fd); return REAL(fdatasync)(fd); }
int flock(int fd, int how) {
    /* A lock that is held is asked for again and again: how often depends on the machine, so only the first counts. */
    static int last_fd = -1, last_how = -1;
    if (fd != last_fd || how != last_how)
        on_any_fd(how & LOCK_UN ? "unlock" : how & LOCK_SH ? "lock shared" : "lock", fd);
    int r = REAL(flock)(fd, how);
    last_fd = r ? fd : -1;
    last_how = how;
    if (!r && fd >= 0 && fd < (int)sizeof held) held[fd] = !(how & LOCK_UN);
    return r;
}
/* A lock ends when its file is closed, which is how the engine lets go of one. */
int close(int fd) {
    if (on && fd >= 0 && fd < (int)sizeof held && held[fd]) {
        on_any_fd("unlock", fd);
        held[fd] = 0;
    }
    return REAL(close)(fd);
}

static int is_id(const char *s, size_t n) {
    if (n != 40 && n != 64) return 0;
    for (size_t i = 0; i < n; i++)
        if (!isdigit((unsigned char)s[i]) && !(s[i] >= 'a' && s[i] <= 'f')) return 0;
    return 1;
}

#define IGNORE_SETTING "config --path --get core.excludesFile"

/* The closed list. Each only reads, and no commit and no fetch changes its answer: the folders of a repository, the person's
 * own ignore file, and what is named by the whole id of a commit or a blob. Gives the kind, or 0 for every other call.
 * The person can change the setting at any time, so its repeat is ignored only while nothing but questions stands between
 * the two (`setting_asked`): a lock, a write, a fetch or a commit in between makes the next one count. */
static const char *fixed_question(const char *program, char *const argv[]) {
    const char *name = strrchr(program, '/');
    if (strcmp(name ? name + 1 : program, "git") || !argv || !argv[0]) return 0;
    char *const *a = argv + 1;
    while (a[0] && a[1] && (!strcmp(a[0], "-C") || !strcmp(a[0], "-c"))) a += 2;
    int n = 0;
    while (a[n]) n++;
    if (n == 2 && !strcmp(a[0], "rev-parse"))
        return !strcmp(a[1], "--show-toplevel") ? "rev-parse --show-toplevel"
             : !strcmp(a[1], "--git-dir")       ? "rev-parse --git-dir"
             : !strcmp(a[1], "--git-common-dir") ? "rev-parse --git-common-dir" : 0;
    if (n == 4 && !strcmp(a[0], "config"))
        return !strcmp(a[1], "--path") && !strcmp(a[2], "--get") && !strcmp(a[3], "core.excludesFile")
             ? IGNORE_SETTING : 0;
    if (n == 4 && !strcmp(a[0], "rev-parse") && !strcmp(a[1], "--verify") && !strcmp(a[2], "--quiet")) {
        const char *end = strstr(a[3], "^{commit}");
        return end && !strcmp(end, "^{commit}") && is_id(a[3], end - a[3]) ? "rev-parse --verify --quiet ID^{commit}" : 0;
    }
    if (n == 3 && !strcmp(a[0], "cat-file") && !strcmp(a[1], "blob")) 
        return is_id(a[2], strcspn(a[2], ":")) ? "cat-file blob ID" : 0;
    return 0;
}

static void note_ignored(const char *file, const char *kind) {
    char line[128];
    int n = snprintf(line, sizeof line, "%s\n", kind);
    int fd = syscall(SYS_openat, AT_FDCWD, file, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    /* A step that is ignored and not counted would be hidden, so the program ends instead. */
    if (fd < 0 || syscall(SYS_write, fd, line, n) != n) abort();
    syscall(SYS_close, fd);
}

/* Whether a call of git is one of those that only read here. */
static int is_question(char *const argv[]) {
    static const char *const all[] = {"rev-parse", "rev-list", "log", "cat-file", "ls-files", "diff", "merge-base", "check-ignore",
                                      "for-each-ref", 0};
    char *const *a = argv + 1;
    while (a[0] && (!strcmp(a[0], "--literal-pathspecs") || (a[1] && (!strcmp(a[0], "-C") || !strcmp(a[0], "-c")))))
        a += a[0][1] == '-' ? 1 : 2;
    if (!a[0]) return 0;
    /* These write in their other forms. */
    if (!strcmp(a[0], "config")) return a[1] && (!strcmp(a[1], "--get") || !strcmp(a[1], "--path"));
    if (!strcmp(a[0], "worktree")) return a[1] && !strcmp(a[1], "list");
    if (!strcmp(a[0], "symbolic-ref")) return a[1] && !strcmp(a[1], "--short");
    for (int i = 0; all[i]; i++)
        if (!strcmp(a[0], all[i])) return 1;
    return 0;
}

static int asked_before(const char *line) {
    static char *asked[4096];
    static int n = 0;
    for (int i = 0; i < n; i++)
        if (!strcmp(asked[i], line)) return 1;
    if (n < 4096) asked[n++] = strdup(line);
    return 0;
}

static void started(const char *program, char *const argv[]) {
    char line[4096] = "";
    for (int i = 1; argv && argv[i]; i++) {
        strncat(line, argv[i], sizeof line - strlen(line) - 2);
        strncat(line, "\x1f", sizeof line - strlen(line) - 1);
    }
    const char *file = on ? getenv("BF_KILL_ASKS_ONCE") : 0, *kind = file ? fixed_question(program, argv) : 0;
    /* A line that fills the buffer may be cut, and then two calls could look alike. */
    int is_setting = kind && !strcmp(kind, IGNORE_SETTING);
    int again = 0;
    if (is_setting) {
        again = setting_asked && !strcmp(setting_asked, line);
        if (!again) setting_asked = strdup(line);
    } else if (kind && strlen(line) < sizeof line - 8) {
        again = asked_before(line);
    } else if (on && !(argv && argv[0] && is_question(argv))) {
        setting_asked = 0;
    }
    if (again) {
        note_ignored(file, kind);
        return;
    }
    step("start", program, line);
}
int posix_spawnp(pid_t *p, const char *f, const posix_spawn_file_actions_t *a, const posix_spawnattr_t *t,
                 char *const argv[], char *const envp[]) {
    started(f, argv);
    return REAL(posix_spawnp)(p, f, a, t, argv, envp);
}
