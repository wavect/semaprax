
/* Process provider for a filesystem command. The one argument names the
   directory that is the authority root. It is opened once; every operation
   walks from that retained descriptor and follows no symbolic link. This is
   the C counterpart of `ScopedFileProvider`, with the same answers. */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

#define SPX_FS_DIRECTORY_FLAGS_V3 (O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
#define SPX_FS_CREATE_FLAGS_V3 (O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC)
#define SPX_FS_MAX_NAMES_V3 1024u

struct spx_fs_root_v3 { int directory; uint64_t temporaries; const char *name; };
struct spx_fs_place_v3 { int parent; char name[SPX_FILESYSTEM_MAX_PATH_BYTES_V2 + 1u]; };

static uint32_t spx_fs_errno_v3(int error) {
    if (error == ENOENT) return SPX_FILESYSTEM_NOT_FOUND_V2;
    if (error == EEXIST) return SPX_FILESYSTEM_ALREADY_EXISTS_V2;
    if (error == EACCES || error == EPERM) return SPX_FILESYSTEM_AUTHORITY_DENIED_V2;
    if (error == ELOOP || error == ENOTDIR) return SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
    return SPX_FILESYSTEM_IO_FAILURE_V2;
}

/* The runtime has checked the path grammar, so every component is nonempty and
   none is `.` or `..`. On success the caller closes `place->parent`. */
static uint32_t spx_fs_locate_v3(void *context, spx_slice_u8_v1 path, uint64_t length, struct spx_fs_place_v3 *place) {
    int parent = fcntl(((struct spx_fs_root_v3 *)context)->directory, F_DUPFD_CLOEXEC, 0);
    if (parent < 0) return spx_fs_errno_v3(errno);
    uint64_t start = UINT64_C(0);
    for (uint64_t index = UINT64_C(0); index <= length; ++index) {
        if (index != length && path.ptr[index] != (uint8_t)'/') continue;
        uint64_t width = index - start;
        memcpy(place->name, path.ptr + start, (size_t)width);
        place->name[width] = '\0';
        start = index + UINT64_C(1);
        if (index == length) break;
        int next = openat(parent, place->name, SPX_FS_DIRECTORY_FLAGS_V3);
        uint32_t code = next < 0 ? spx_fs_errno_v3(errno) : UINT32_C(0);
        (void)close(parent);
        if (code != UINT32_C(0)) return code;
        parent = next;
    }
    place->parent = parent;
    return UINT32_C(0);
}

static bool spx_fs_write_all_v3(int file, const uint8_t *bytes, uint64_t length) {
    uint64_t offset = UINT64_C(0);
    while (offset < length) {
        ssize_t count = write(file, bytes + (size_t)offset, (size_t)(length - offset));
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return false;
        offset += (uint64_t)count;
    }
    return true;
}

static uint32_t spx_fs_read_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint8_t *bytes, uint64_t capacity, uint64_t *written) {
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    int file = openat(place.parent, place.name, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
    if (file < 0) code = spx_fs_errno_v3(errno);
    (void)close(place.parent);
    if (code != UINT32_C(0)) return code;
    struct stat metadata;
    if (fstat(file, &metadata) != 0) code = spx_fs_errno_v3(errno);
    else if (!S_ISREG(metadata.st_mode)) code = SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
    uint64_t used = UINT64_C(0);
    while (code == UINT32_C(0)) {
        /* One byte beyond a full buffer tells "exactly full" from "too long". */
        uint8_t probe;
        bool full = used == capacity;
        ssize_t count = read(file, full ? &probe : bytes + (size_t)used, full ? 1u : (size_t)(capacity - used));
        if (count < 0 && errno == EINTR) continue;
        if (count == 0) break;
        if (count < 0) code = SPX_FILESYSTEM_IO_FAILURE_V2;
        else if (full) code = SPX_FILESYSTEM_CAPACITY_EXCEEDED_V2;
        else used += (uint64_t)count;
    }
    (void)close(file);
    if (code == UINT32_C(0)) *written = used;
    return code;
}

static uint32_t spx_fs_write_new_v3(void *context, spx_slice_u8_v1 path, uint64_t length, spx_slice_u8_v1 data, uint64_t data_length, uint64_t *out) {
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    int file = openat(place.parent, place.name, SPX_FS_CREATE_FLAGS_V3, 0600);
    if (file < 0) code = spx_fs_errno_v3(errno);
    (void)close(place.parent);
    if (code != UINT32_C(0)) return code;
    if (!spx_fs_write_all_v3(file, data.ptr, data_length)) code = SPX_FILESYSTEM_IO_FAILURE_V2;
    (void)close(file);
    if (code == UINT32_C(0)) *out = data_length;
    return code;
}

static uint32_t spx_fs_stat_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint64_t *out) {
    if (length == UINT64_C(0)) {
        *out = UINT64_C(2);
        return UINT32_C(0);
    }
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    struct stat metadata;
    if (fstatat(place.parent, place.name, &metadata, AT_SYMLINK_NOFOLLOW) != 0) code = spx_fs_errno_v3(errno);
    (void)close(place.parent);
    if (code != UINT32_C(0)) return code;
    if (S_ISDIR(metadata.st_mode)) {
        *out = UINT64_C(2);
        return UINT32_C(0);
    }
    if (!S_ISREG(metadata.st_mode)) return SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
    if (metadata.st_size < 0 || (uint64_t)metadata.st_size >= UINT64_MAX / UINT64_C(4)) return SPX_FILESYSTEM_CAPACITY_EXCEEDED_V2;
    *out = (uint64_t)metadata.st_size * UINT64_C(4) + UINT64_C(1);
    return UINT32_C(0);
}

static int spx_fs_compare_names_v3(const void *left, const void *right) {
    return strcmp(*(char *const *)left, *(char *const *)right);
}

/* Write the canonical listing of an opened directory, and close it. */
static uint32_t spx_fs_list_opened_v3(int directory, uint8_t *bytes, uint64_t capacity, uint64_t *written) {
    uint32_t code = UINT32_C(0);
    DIR *entries = fdopendir(directory);
    if (entries == NULL) {
        code = spx_fs_errno_v3(errno);
        (void)close(directory);
        return code;
    }
    char *names[SPX_FS_MAX_NAMES_V3];
    size_t count = 0u;
    while (code == UINT32_C(0)) {
        errno = 0;
        const struct dirent *entry = readdir(entries);
        if (entry == NULL) {
            if (errno != 0) code = spx_fs_errno_v3(errno);
            break;
        }
        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) continue;
        if (count == SPX_FS_MAX_NAMES_V3) {
            code = SPX_FILESYSTEM_CAPACITY_EXCEEDED_V2;
            break;
        }
        size_t size = strlen(entry->d_name) + 1u;
        names[count] = (char *)malloc(size);
        if (names[count] == NULL) {
            code = SPX_FILESYSTEM_IO_FAILURE_V2;
            break;
        }
        memcpy(names[count], entry->d_name, size);
        ++count;
    }
    (void)closedir(entries);
    if (count != 0u) qsort(names, count, sizeof(names[0]), spx_fs_compare_names_v3);
    uint64_t used = UINT64_C(0);
    for (size_t index = 0u; index < count; ++index) {
        uint64_t size = (uint64_t)strlen(names[index]) + UINT64_C(1);
        if (code == UINT32_C(0) && size > capacity - used) code = SPX_FILESYSTEM_CAPACITY_EXCEEDED_V2;
        if (code == UINT32_C(0)) {
            memcpy(bytes + (size_t)used, names[index], (size_t)size);
            used += size;
        }
        free(names[index]);
    }
    if (code == UINT32_C(0)) *written = used;
    return code;
}

static uint32_t spx_fs_list_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint8_t *bytes, uint64_t capacity, uint64_t *written) {
    int directory;
    uint32_t code = UINT32_C(0);
    if (length == UINT64_C(0)) {
        /* A new description, so the retained root keeps its own position. */
        directory = openat(((struct spx_fs_root_v3 *)context)->directory, ".", SPX_FS_DIRECTORY_FLAGS_V3);
        if (directory < 0) code = spx_fs_errno_v3(errno);
    } else {
        struct spx_fs_place_v3 place;
        code = spx_fs_locate_v3(context, path, length, &place);
        if (code != UINT32_C(0)) return code;
        directory = openat(place.parent, place.name, SPX_FS_DIRECTORY_FLAGS_V3);
        if (directory < 0) code = spx_fs_errno_v3(errno);
        (void)close(place.parent);
    }
    if (code != UINT32_C(0)) return code;
    return spx_fs_list_opened_v3(directory, bytes, capacity, written);
}

#ifdef SPX_FILESYSTEM_LIST_CHECKED_V3
/* Whether the retained root can still be searched and is still linked. Both
   tests are needed: a removed root may still open as `.` on Linux. */
static uint32_t spx_fs_root_live_v3(const struct spx_fs_root_v3 *root) {
    int probe = openat(root->directory, ".", SPX_FS_DIRECTORY_FLAGS_V3);
    if (probe < 0) return errno == EACCES || errno == EPERM ? SPX_FILESYSTEM_AUTHORITY_DENIED_V2 : SPX_FILESYSTEM_IO_FAILURE_V2;
    struct stat metadata, named;
    bool live = fstat(probe, &metadata) == 0 && metadata.st_nlink != 0 &&
        lstat(root->name, &named) == 0 && metadata.st_dev == named.st_dev && metadata.st_ino == named.st_ino;
    (void)close(probe);
    return live ? UINT32_C(0) : SPX_FILESYSTEM_IO_FAILURE_V2;
}

/* Only open directories. A no-follow lookup after a refused open may
   classify the entry but never authorizes a second open. An ambiguous
   EACCES may be a policy refusal and must stay a denial. */
static uint32_t spx_fs_open_listed_v3(int parent, const char *name, int *opened) {
    *opened = openat(parent, name, SPX_FS_DIRECTORY_FLAGS_V3);
    if (*opened >= 0) return UINT32_C(0);
    int error = errno;
    struct stat metadata;
    if (error == ENOTDIR || error == EACCES) {
        if (fstatat(parent, name, &metadata, AT_SYMLINK_NOFOLLOW) != 0) return spx_fs_errno_v3(errno);
        if (error == ENOTDIR && !S_ISREG(metadata.st_mode)) return SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
        if (error == EACCES && (!S_ISDIR(metadata.st_mode) || (metadata.st_mode & 0444) != 0))
            return SPX_FILESYSTEM_AUTHORITY_DENIED_V2;
    } else if (error != ENOENT) {
        return spx_fs_errno_v3(error);
    }
    if (fstat(parent, &metadata) != 0 || metadata.st_nlink == 0) return SPX_FILESYSTEM_IO_FAILURE_V2;
    return SPX_FILESYSTEM_UNAVAILABLE_V3;
}

/* A missing, non-directory or unreadable component is unavailable. The root
   itself never is: it is the authority, not an entry within it. */
static uint32_t spx_fs_list_checked_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint8_t *bytes, uint64_t capacity, uint64_t *written) {
    const struct spx_fs_root_v3 *root = (const struct spx_fs_root_v3 *)context;
    uint32_t initial = spx_fs_root_live_v3(root);
    if (initial != UINT32_C(0)) return initial;
    int directory = openat(root->directory, ".", SPX_FS_DIRECTORY_FLAGS_V3);
    if (directory < 0) return errno == EACCES || errno == EPERM ? SPX_FILESYSTEM_AUTHORITY_DENIED_V2 : SPX_FILESYSTEM_IO_FAILURE_V2;
    uint32_t code = UINT32_C(0);
    uint64_t start = UINT64_C(0);
    while (code == UINT32_C(0) && start < length) {
        char name[SPX_FILESYSTEM_MAX_PATH_BYTES_V2 + 1u];
        uint64_t end = start;
        while (end < length && path.ptr[end] != (uint8_t)'/') ++end;
        memcpy(name, path.ptr + start, (size_t)(end - start));
        name[end - start] = '\0';
        start = end + UINT64_C(1);
        int next = -1;
        code = spx_fs_open_listed_v3(directory, name, &next);
        (void)close(directory);
        directory = next;
    }
    if (code == UINT32_C(0)) code = spx_fs_list_opened_v3(directory, bytes, capacity, written);
    /* Checked last: a root removed at any earlier point is still removed now,
       so its missing entries cannot pass for an unavailable or empty one. */
    if (code == UINT32_C(0) || code == SPX_FILESYSTEM_UNAVAILABLE_V3) {
        uint32_t live = spx_fs_root_live_v3(root);
        if (live != UINT32_C(0)) code = live;
    }
    if (code != UINT32_C(0)) *written = UINT64_C(0);
    return code;
}
#endif

static uint32_t spx_fs_create_dir_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint64_t *out) {
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    if (mkdirat(place.parent, place.name, 0700) != 0) code = spx_fs_errno_v3(errno);
    (void)close(place.parent);
    *out = UINT64_C(0);
    return code;
}

static uint32_t spx_fs_remove_v3(void *context, spx_slice_u8_v1 path, uint64_t length, uint64_t *out) {
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    struct stat metadata;
    if (fstatat(place.parent, place.name, &metadata, AT_SYMLINK_NOFOLLOW) != 0) code = spx_fs_errno_v3(errno);
    else if (!S_ISDIR(metadata.st_mode) && !S_ISREG(metadata.st_mode)) code = SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
    else if (unlinkat(place.parent, place.name, S_ISDIR(metadata.st_mode) ? AT_REMOVEDIR : 0) != 0) code = spx_fs_errno_v3(errno);
    (void)close(place.parent);
    *out = UINT64_C(0);
    return code;
}

/* Replace one name through a private temporary file and a rename in the same
   directory. `*uncertain` is set only for a rename that reports EIO, where the
   replacement may or may not have happened. */
static uint32_t spx_fs_replace_v3(void *context, spx_slice_u8_v1 path, uint64_t length, spx_slice_u8_v1 data, uint64_t data_length, bool *uncertain) {
    struct spx_fs_root_v3 *root = (struct spx_fs_root_v3 *)context;
    struct spx_fs_place_v3 place;
    uint32_t code = spx_fs_locate_v3(context, path, length, &place);
    if (code != UINT32_C(0)) return code;
    struct stat metadata;
    if (fstatat(place.parent, place.name, &metadata, AT_SYMLINK_NOFOLLOW) == 0) {
        if (!S_ISREG(metadata.st_mode)) code = SPX_FILESYSTEM_INVALID_FILE_TYPE_V2;
    } else if (errno != ENOENT) {
        code = spx_fs_errno_v3(errno);
    }
    char temporary[64];
    int file = -1;
    for (unsigned attempt = 0u; code == UINT32_C(0) && file < 0 && attempt < 64u; ++attempt) {
        (void)snprintf(temporary, sizeof(temporary), ".semaprax-atomic-%ld-%llu", (long)getpid(), (unsigned long long)root->temporaries++);
        if (strcmp(temporary, place.name) == 0) continue;
        file = openat(place.parent, temporary, SPX_FS_CREATE_FLAGS_V3, 0600);
        if (file < 0 && errno != EEXIST) code = spx_fs_errno_v3(errno);
    }
    if (code == UINT32_C(0) && file < 0) code = SPX_FILESYSTEM_IO_FAILURE_V2;
    if (file >= 0) {
        if (!spx_fs_write_all_v3(file, data.ptr, data_length)) code = SPX_FILESYSTEM_IO_FAILURE_V2;
        (void)close(file);
        if (code == UINT32_C(0) && renameat(place.parent, temporary, place.parent, place.name) != 0) {
            *uncertain = errno == EIO;
            code = spx_fs_errno_v3(errno);
        }
        if (code != UINT32_C(0)) (void)unlinkat(place.parent, temporary, 0);
    }
    (void)close(place.parent);
    return code;
}

static uint32_t spx_fs_write_atomic_v3(void *context, spx_slice_u8_v1 path, uint64_t length, spx_slice_u8_v1 data, uint64_t data_length, uint64_t *out) {
    bool uncertain = false;
    uint32_t code = spx_fs_replace_v3(context, path, length, data, data_length, &uncertain);
    if (code == UINT32_C(0)) *out = data_length;
    return code;
}

/* 0 is published, 1 is not published and 2 is uncertain. */
static uint32_t spx_fs_write_atomic_checked_v3(void *context, spx_slice_u8_v1 path, uint64_t length, spx_slice_u8_v1 data, uint64_t data_length, uint64_t *out) {
    bool uncertain = false;
    uint32_t code = spx_fs_replace_v3(context, path, length, data, data_length, &uncertain);
    *out = code == UINT32_C(0) ? UINT64_C(0) : uncertain ? UINT64_C(2) : UINT64_C(1);
    return UINT32_C(0);
}

/* 0 when the command answers true, 1 when it answers false, 2 on a failure. */
int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("SEMAPRAX filesystem command: give the directory it may use as its one argument\n", stderr);
        return 2;
    }
    struct spx_fs_root_v3 root = {.directory = open(argv[1], SPX_FS_DIRECTORY_FLAGS_V3), .name = argv[1]};
    if (root.directory < 0) {
        fprintf(stderr, "SEMAPRAX filesystem command: cannot open the directory: %s\n", strerror(errno));
        return 2;
    }
    const struct spx_filesystem_callbacks_v3 callbacks = {
        .context = &root,
        .read = SPX_FS_MAY_READ_V3 ? spx_fs_read_v3 : NULL,
        .stat = SPX_FS_MAY_READ_V3 ? spx_fs_stat_v3 : NULL,
        .list = SPX_FS_MAY_READ_V3 ? spx_fs_list_v3 : NULL,
        .write_new = SPX_FS_MAY_WRITE_V3 ? spx_fs_write_new_v3 : NULL,
        .create_dir = SPX_FS_MAY_WRITE_V3 ? spx_fs_create_dir_v3 : NULL,
        .remove = SPX_FS_MAY_WRITE_V3 ? spx_fs_remove_v3 : NULL,
        .write_atomic = SPX_FS_MAY_WRITE_V3 ? spx_fs_write_atomic_v3 : NULL,
        .write_atomic_checked = SPX_FS_MAY_WRITE_V3 ? spx_fs_write_atomic_checked_v3 : NULL,
        .settle = NULL,
#ifdef SPX_FILESYSTEM_LIST_CHECKED_V3
        .list_checked = SPX_FS_MAY_READ_V3 ? spx_fs_list_checked_v3 : NULL,
#endif
    };
    struct spx_filesystem_command_result_v3 result;
    int ran = spx_run_filesystem_command_v3(&callbacks, &result);
    (void)close(root.directory);
    if (ran != 1) {
        fputs("SEMAPRAX filesystem command failed\n", stderr);
        return 2;
    }
    if (!result.semantic_success) {
        fprintf(stderr, "SEMAPRAX filesystem command failed with `%s` status %u\n", result.status_domain, (unsigned)result.status_code);
        return 2;
    }
    return result.matched ? 0 : 1;
}
