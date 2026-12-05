// The lab homeservers reach nothing off this machine over TCP: loaded into a lab asaroton
// (LD_PRELOAD, scripts/lab.sh), it refuses every TCP connection to an address that is not
// loopback, with "Network is unreachable", and says so on standard error, which is the
// server's log:
//
//   lab-noegress: refused a TCP connection to 1.1.1.1:443
//
// Why: a pusher names its push gateway, and Element X on the emulator falls back to the
// public matrix.gateway.unifiedpush.org whenever the lab's ntfy is down. asaroton only
// keeps pushes away from internal addresses (`allowed_internal_ranges`) and has no setting
// that limits gateways to some; systemd's IPAddressDeny= is ignored in a user unit ("unit
// configures an IP firewall, but not running as root"). Everything a lab server talks to over
// TCP is on loopback: PostgreSQL, the tests' push gateway and ntfy on 127.0.0.2, the clients
// (the emulators through adb reverse, the Mac through ssh tunnels). Link previews are answered
// by the lab proxy, federation is off.
//
// Only TCP: pushes, previews, media and federation all go over HTTP, which is TCP (and a
// pusher's URL can only be http or https). UDP is left alone: the SFU in the server sends its
// media over it, also to this machine's own non-loopback addresses (its candidates are on every
// interface), and the address lookups go to the resolver on 127.0.0.53.
//
// Built by scripts/lab.sh into .lab/; `scripts/lab.sh egress-check` shows that it holds.
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <netinet/in.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

static int (*real_connect)(int, const struct sockaddr *, socklen_t);
static ssize_t (*real_sendto)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
static ssize_t (*real_sendmsg)(int, const struct msghdr *, int);

// (Also called from each of them: another library's constructor may connect before this
// one has run.)
__attribute__((constructor)) static void noegress_init(void) {
    if (!real_connect) real_connect = dlsym(RTLD_NEXT, "connect");
    if (!real_sendto) real_sendto = dlsym(RTLD_NEXT, "sendto");
    if (!real_sendmsg) real_sendmsg = dlsym(RTLD_NEXT, "sendmsg");
}

// Whether an address stays on this machine: loopback, or the unspecified address (which
// Linux connects to loopback). Anything that is not IPv4 or IPv6 is not this guard's.
static int stays_here(const struct sockaddr *address, socklen_t length) {
    if (address == NULL) return 1;
    if (address->sa_family == AF_INET && length >= (socklen_t)sizeof(struct sockaddr_in)) {
        uint32_t ip = ntohl(((const struct sockaddr_in *)address)->sin_addr.s_addr);
        return (ip >> 24) == 127 || ip == 0;
    }
    if (address->sa_family == AF_INET6 && length >= (socklen_t)sizeof(struct sockaddr_in6)) {
        const struct in6_addr *ip = &((const struct sockaddr_in6 *)address)->sin6_addr;
        if (IN6_IS_ADDR_LOOPBACK(ip) || IN6_IS_ADDR_UNSPECIFIED(ip)) return 1;
        // ::ffff:127.x.y.z and ::ffff:0.0.0.0
        if (IN6_IS_ADDR_V4MAPPED(ip)) return ip->s6_addr[12] == 127 || (ip->s6_addr[12] | ip->s6_addr[13] | ip->s6_addr[14] | ip->s6_addr[15]) == 0;
        return 0;
    }
    // An IP address too short to read is refused rather than guessed at.
    return address->sa_family != AF_INET && address->sa_family != AF_INET6;
}

static int is_tcp(int fd) {
    int type = 0;
    socklen_t length = sizeof type;
    // (A socket whose type cannot be read is taken for TCP: refused rather than let through.)
    return getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &length) != 0 || type == SOCK_STREAM;
}

static void say_refused(const struct sockaddr *address) {
    char ip[INET6_ADDRSTRLEN] = "?", line[160];
    unsigned port = 0;
    if (address->sa_family == AF_INET) {
        const struct sockaddr_in *v4 = (const struct sockaddr_in *)address;
        inet_ntop(AF_INET, &v4->sin_addr, ip, sizeof ip);
        port = ntohs(v4->sin_port);
    } else if (address->sa_family == AF_INET6) {
        const struct sockaddr_in6 *v6 = (const struct sockaddr_in6 *)address;
        inet_ntop(AF_INET6, &v6->sin6_addr, ip, sizeof ip);
        port = ntohs(v6->sin6_port);
    }
    int n = snprintf(line, sizeof line, "lab-noegress: refused a TCP connection to %s%s%s:%u\n",
                     address->sa_family == AF_INET6 ? "[" : "", ip,
                     address->sa_family == AF_INET6 ? "]" : "", port);
    if (n > 0) {
        ssize_t ignored = write(STDERR_FILENO, line, (size_t)n < sizeof line ? (size_t)n : sizeof line - 1);
        (void)ignored;
    }
}

int connect(int fd, const struct sockaddr *address, socklen_t length) {
    noegress_init();
    if (!stays_here(address, length) && is_tcp(fd)) {
        say_refused(address);
        errno = ENETUNREACH;
        return -1;
    }
    return real_connect(fd, address, length);
}

// TCP Fast Open connects in a send with MSG_FASTOPEN, without connect().
ssize_t sendto(int fd, const void *buffer, size_t size, int flags, const struct sockaddr *address, socklen_t length) {
    noegress_init();
    if ((flags & MSG_FASTOPEN) && !stays_here(address, length) && is_tcp(fd)) {
        say_refused(address);
        errno = ENETUNREACH;
        return -1;
    }
    return real_sendto(fd, buffer, size, flags, address, length);
}

ssize_t sendmsg(int fd, const struct msghdr *message, int flags) {
    noegress_init();
    if ((flags & MSG_FASTOPEN) && message != NULL && !stays_here(message->msg_name, message->msg_namelen) && is_tcp(fd)) {
        say_refused(message->msg_name);
        errno = ENETUNREACH;
        return -1;
    }
    return real_sendmsg(fd, message, flags);
}
