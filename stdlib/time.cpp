#include <ctime>
#include <chrono>

extern "C" {

int64_t cyz_time_now_ms() {
    return (int64_t)std::chrono::duration_cast<std::chrono::milliseconds>(
        std::chrono::system_clock::now().time_since_epoch()).count();
}

int cyz_time_year() {
    std::time_t t = std::time(nullptr);
    std::tm* tm = std::localtime(&t);
    return tm ? tm->tm_year + 1900 : 0;
}

}
