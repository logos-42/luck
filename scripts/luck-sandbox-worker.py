#!/usr/bin/env python3
"""Kernel-level sandbox launcher for Luck generated binaries (Linux x86_64).

Usage: luck-sandbox-worker.py <binary> <sandbox_dir>
The sandbox_dir is the ONLY writable/readable project location; system libs,
/usr, /lib, /lib64, /bin, /sbin, /etc/ld.so.cache, /dev/null, /dev/urandom
are read-only/exec allowed. Applies:
  1. Landlock FS ruleset (deny-by-default filesystem access)
  2. drop UID/GID to nobody (65534)
  3. no_new_privs + seccomp BPF denylist (network, mount/ns, ptrace, modules,
     keyring, bpf, io_uring, perf, etc.)
  4. rlimits (CPU, core, fsize, nofile)
Then execve(binary) with a minimal environment.
"""
import ctypes
import os
import resource
import sys

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long

SYS_landlock_create_ruleset = 444
SYS_landlock_add_rule = 445
SYS_landlock_restrict_self = 446
LANDLOCK_CREATE_RULESET_VERSION = 1
LANDLOCK_RULE_PATH_BENEATH = 1

# access fs bits
FS_EXECUTE = 1 << 0
FS_WRITE_FILE = 1 << 1
FS_READ_FILE = 1 << 2
FS_READ_DIR = 1 << 3
FS_REMOVE_DIR = 1 << 4
FS_REMOVE_FILE = 1 << 5
FS_MAKE_CHAR = 1 << 6
FS_MAKE_DIR = 1 << 7
FS_MAKE_REG = 1 << 8
FS_MAKE_SOCK = 1 << 9
FS_MAKE_FIFO = 1 << 10
FS_MAKE_BLOCK = 1 << 11
FS_MAKE_SYM = 1 << 12
FS_REFER = 1 << 13
FS_TRUNCATE = 1 << 14


class RulesetAttr(ctypes.Structure):
    _fields_ = [("handled_access_fs", ctypes.c_uint64)]


class PathBeneathAttr(ctypes.Structure):
    _fields_ = [("allowed_access", ctypes.c_uint64), ("parent_fd", ctypes.c_int32)]


class SockFilter(ctypes.Structure):
    _fields_ = [("code", ctypes.c_uint16), ("jt", ctypes.c_uint8),
                ("jf", ctypes.c_uint8), ("k", ctypes.c_uint32)]


class SockFprog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_uint16), ("filter", ctypes.POINTER(SockFilter))]


def landlock_abi():
    r = libc.syscall(SYS_landlock_create_ruleset, ctypes.c_void_p(0),
                     ctypes.c_size_t(0), ctypes.c_uint(LANDLOCK_CREATE_RULESET_VERSION))
    if r < 0:
        return 0
    return int(r)


def setup_landlock(sandbox_dir, binary):
    abi = landlock_abi()
    if abi < 1:
        raise RuntimeError("landlock unavailable")
    handled = FS_EXECUTE | FS_WRITE_FILE | FS_READ_FILE | FS_READ_DIR | \
        FS_REMOVE_DIR | FS_REMOVE_FILE | FS_MAKE_CHAR | FS_MAKE_DIR | \
        FS_MAKE_REG | FS_MAKE_SOCK | FS_MAKE_FIFO | FS_MAKE_BLOCK | FS_MAKE_SYM
    if abi >= 2:
        handled |= FS_REFER
    if abi >= 3:
        handled |= FS_TRUNCATE
    attr = RulesetAttr(handled)
    rfd = libc.syscall(SYS_landlock_create_ruleset, ctypes.byref(attr),
                       ctypes.sizeof(attr), ctypes.c_uint(0))
    if rfd < 0:
        raise OSError(ctypes.get_errno(), "landlock_create_ruleset")
    O_PATH = getattr(os, "O_PATH", 0o10000000)

    def add(path, access):
        if not os.path.exists(path):
            return
        fd = os.open(path, O_PATH | os.O_CLOEXEC)
        try:
            pb = PathBeneathAttr(access & handled, fd)
            r = libc.syscall(SYS_landlock_add_rule, ctypes.c_int(rfd),
                             ctypes.c_int(LANDLOCK_RULE_PATH_BENEATH),
                             ctypes.byref(pb), ctypes.c_uint(0))
            if r != 0:
                raise OSError(ctypes.get_errno(), "landlock_add_rule " + path)
        finally:
            os.close(fd)

    ro = FS_EXECUTE | FS_READ_FILE | FS_READ_DIR
    for d in ("/usr", "/lib", "/lib64", "/bin", "/sbin"):
        add(d, ro)
    add("/etc/ld.so.cache", FS_READ_FILE)
    add("/etc/localtime", FS_READ_FILE)
    add("/dev/null", FS_READ_FILE | FS_WRITE_FILE)
    add("/dev/urandom", FS_READ_FILE)
    add(binary, FS_EXECUTE | FS_READ_FILE)
    add(sandbox_dir, handled)
    return rfd


def install_seccomp():
    deny = [
        41, 42, 43, 44, 45, 46, 47, 49, 50, 53, 54, 55,  # sockets
        101, 103, 105, 106, 107, 108, 113, 114, 117, 119,  # ptrace/syslog/uid/gid
        126, 135, 154, 155, 159, 161, 163, 165, 166, 167, 168, 169, 170, 171,
        172, 173, 174, 175, 176, 179, 212, 227, 228, 246, 248, 249, 250,
        272, 298, 304, 308, 310, 311, 320, 321, 322, 323, 324,
        425, 426, 427, 428, 429, 430, 431, 432, 433, 442,
    ]
    insns = [SockFilter(0x20, 0, 0, 0)]  # ld nr
    for nr in deny:
        insns.append(SockFilter(0x15, 0, 1, nr))      # jeq nr, next, skip
        insns.append(SockFilter(0x06, 0, 0, 0x00050001))  # ret ERRNO(EPERM)
    insns.append(SockFilter(0x06, 0, 0, 0x7FFF0000))  # ret ALLOW
    arr = (SockFilter * len(insns))(*insns)
    prog = SockFprog(len(insns), arr)
    if libc.prctl(38, 1, 0, 0, 0) != 0:  # PR_SET_NO_NEW_PRIVS
        raise OSError(ctypes.get_errno(), "prctl NO_NEW_PRIVS")
    if libc.prctl(22, 2, ctypes.byref(prog), 0, 0) != 0:  # PR_SET_SECCOMP FILTER
        raise OSError(ctypes.get_errno(), "prctl SECCOMP")


def main():
    if len(sys.argv) < 3:
        sys.stderr.write("usage: luck-sandbox-worker.py <binary> <sandbox_dir> [args...]\n")
        return 2
    binary = os.path.abspath(sys.argv[1])
    sandbox = os.path.abspath(sys.argv[2])
    rfd = setup_landlock(sandbox, binary)
    if libc.prctl(38, 1, 0, 0, 0) != 0:
        raise OSError(ctypes.get_errno(), "prctl NO_NEW_PRIVS")
    os.setgroups([])
    os.setgid(65534)
    os.setuid(65534)
    os.chdir(sandbox)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_CPU, (30, 30))
    resource.setrlimit(resource.RLIMIT_FSIZE, (64 * 1024 * 1024, 64 * 1024 * 1024))
    resource.setrlimit(resource.RLIMIT_NOFILE, (128, 128))
    install_seccomp()
    r = libc.syscall(SYS_landlock_restrict_self, ctypes.c_int(rfd), ctypes.c_uint(0))
    if r != 0:
        raise OSError(ctypes.get_errno(), "landlock_restrict_self")
    env = {
        "PATH": "/usr/bin:/bin",
        "HOME": sandbox,
        "TMPDIR": sandbox,
        "LUCK_SRC": os.environ.get("LUCK_SRC", sandbox + "/in.luck"),
        "LUCK_OUT": os.environ.get("LUCK_OUT", sandbox + "/out.lasm"),
        "LUCK_CACHE": "0",
        "LUCK_TYPED": os.environ.get("LUCK_TYPED", "1"),
    }
    extra = sys.argv[3:]
    os.execve(binary, [binary] + extra, env)
    return 127


if __name__ == "__main__":
    sys.exit(main())
