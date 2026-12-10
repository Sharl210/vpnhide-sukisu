// Host-side probe for the KernelSU KPM extension ABI.
//
// Compiled for the device and run as root. It exercises exactly the sequence
// the activator uses: find the driver fd, then call the KPM extension ops.
// Keeping this out of the Rust build means it can be iterated on the device in
// seconds instead of waiting for a CI round trip.
//
// Build (on a host with an aarch64 Android toolchain):
//   aarch64-linux-android28-clang -O2 -o ksuprobe ksuprobe.c
//
// Everything here is read-only: NUM, LIST, INFO, and a ctl0 "status" read.

#include <errno.h>
#include <fcntl.h>
#include <linux/reboot.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/reboot.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <dirent.h>

#define KSU_IOCTL_EXTENSION 0xc0204b2cUL
#define KSU_EXTENSION_IO 3u
#define KSU_EXTENSION_KPM 0u
#define KSU_EXTENSION_API_VERSION 2u

#define KSU_KPM_LOAD 1u
#define KSU_KPM_NUM 3u
#define KSU_KPM_LIST 4u
#define KSU_KPM_INFO 5u
#define KSU_KPM_CONTROL 6u
#define KSU_KPM_CONTROL_OUT 11u

#define KSU_INSTALL_MAGIC1 0xDEADBEEF
#define KSU_INSTALL_MAGIC2 0xCAFEBABE

struct ksu_extension_cmd {
    uint32_t id, op, supported, api_version;
    uint64_t value, user_ptr;
};

struct ksu_kpm_cmd {
    uint64_t control_code, arg1, arg2, result_code;
};

struct ksu_kpm_control_out_cmd {
    uint64_t args, out, outlen;
};

static int find_fd(void)
{
    DIR *d = opendir("/proc/self/fd");
    int fallback = -1, found = -1;
    struct dirent *e;
    if (!d) return -1;
    while ((e = readdir(d))) {
        char path[64], target[256];
        ssize_t n;
        if (e->d_name[0] < '0' || e->d_name[0] > '9') continue;
        snprintf(path, sizeof(path), "/proc/self/fd/%s", e->d_name);
        n = readlink(path, target, sizeof(target) - 1);
        if (n <= 0) continue;
        target[n] = 0;
        if (!strcmp(target, "anon_inode:[ksu_driver_su]")) { found = atoi(e->d_name); break; }
        if (!strcmp(target, "anon_inode:[ksu_driver]")) fallback = atoi(e->d_name);
    }
    closedir(d);
    return found >= 0 ? found : fallback;
}

static int install_fd(void)
{
    int fd = -1;
    syscall(SYS_reboot, KSU_INSTALL_MAGIC1, KSU_INSTALL_MAGIC2, 0, &fd);
    return fd;
}

static long kpm_io(int fd, uint32_t code, uint64_t arg1, uint64_t arg2)
{
    int32_t result = -1;
    struct ksu_kpm_cmd kpm = { code, arg1, arg2, (uint64_t)&result };
    struct ksu_extension_cmd ext;
    memset(&ext, 0, sizeof(ext));
    ext.id = KSU_EXTENSION_KPM;
    ext.op = KSU_EXTENSION_IO;
    ext.api_version = KSU_EXTENSION_API_VERSION;
    ext.user_ptr = (uint64_t)&kpm;

    if (ioctl(fd, KSU_IOCTL_EXTENSION, &ext) < 0) {
        fprintf(stderr, "  ioctl failed: %s\n", strerror(errno));
        return -errno;
    }
    return result;
}

int main(void)
{
    int fd, rc;
    char buf[4096];
    uint32_t after;

    printf("== fd discovery ==\n");
    fd = find_fd();
    printf("  inherited fd: %d\n", fd);
    if (fd < 0) {
        fd = install_fd();
        printf("  install-fallback fd: %d (errno=%s)\n", fd, fd < 0 ? strerror(errno) : "-");
    }
    if (fd < 0) {
        printf("  RESULT: no driver fd, KSU ABI unreachable\n");
        return 1;
    }

    printf("== KPM NUM ==\n");
    rc = kpm_io(fd, KSU_KPM_NUM, 0, 0);
    printf("  rc=%d\n", rc);

    printf("== KPM LIST ==\n");
    memset(buf, 0, sizeof(buf));
    rc = kpm_io(fd, KSU_KPM_LIST, (uint64_t)buf, sizeof(buf));
    printf("  rc=%d list=[%s]\n", rc, buf);

    printf("== KPM INFO vpnhide ==\n");
    memset(buf, 0, sizeof(buf));
    rc = kpm_io(fd, KSU_KPM_INFO, (uint64_t)"vpnhide", (uint64_t)buf);
    printf("  rc=%d\n%s\n", rc, buf);

    printf("== ctl0 status via CONTROL_OUT ==\n");
    memset(buf, 0, sizeof(buf));
    {
        char args[] = "vpnhide 1 status";
        struct ksu_kpm_control_out_cmd out = {
            (uint64_t)args, (uint64_t)buf, sizeof(buf)
        };
        rc = kpm_io(fd, KSU_KPM_CONTROL_OUT, (uint64_t)"vpnhide", (uint64_t)&out);
        printf("  rc=%d reply=[%.*s]\n", rc, rc > 0 ? rc : 0, buf);
    }

    printf("== ctl0 stats via CONTROL_OUT ==\n");
    memset(buf, 0, sizeof(buf));
    {
        char args[] = "vpnhide 1 stats 0";
        struct ksu_kpm_control_out_cmd out = {
            (uint64_t)args, (uint64_t)buf, sizeof(buf)
        };
        rc = kpm_io(fd, KSU_KPM_CONTROL_OUT, (uint64_t)"vpnhide", (uint64_t)&out);
        printf("  rc=%d\n", rc);
        if (rc > 0) printf("%.*s\n", rc, buf);
    }
    (void)after;
    return 0;
}