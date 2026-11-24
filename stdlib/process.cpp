#include <cstdlib>
#include <cstdio>

extern "C" {

int cyz_process_system(const char* cmd) { return std::system(cmd); }
const char* cyz_process_getenv(const char* name) {
    const char* v = std::getenv(name);
    return v ? v : "";
}

}
