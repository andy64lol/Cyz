#include <sys/socket.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <unistd.h>
#include <vector>
#include <string>
#include <cstdlib>
#include <cstring>

static std::vector<int> socks;

extern "C" {

long long cyz_net_connect(const char* host, int port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons((unsigned short)port);
    if (inet_pton(AF_INET, host, &addr.sin_addr) <= 0) {
        close(fd);
        return -1;
    }
    if (connect(fd, (struct sockaddr*)&addr, sizeof(addr)) < 0) {
        close(fd);
        return -1;
    }
    socks.push_back(fd);
    return (long long)(socks.size() - 1);
}

int cyz_net_send(long long h, const char* data) {
    if (h < 0 || (size_t)h >= socks.size()) return 0;
    ssize_t n = send(socks[h], data, strlen(data), 0);
    return n >= 0 ? 1 : 0;
}

char* cyz_net_recv(long long h) {
    if (h < 0 || (size_t)h >= socks.size()) return nullptr;
    char buf[4096];
    ssize_t n = recv(socks[h], buf, sizeof(buf) - 1, 0);
    if (n <= 0) return nullptr;
    buf[n] = 0;
    char* out = (char*)std::malloc(n + 1);
    std::memcpy(out, buf, n + 1);
    return out;
}

void cyz_net_close(long long h) {
    if (h < 0 || (size_t)h >= socks.size()) return;
    if (socks[h] >= 0) close(socks[h]);
    socks[h] = -1;
}

}
