#include <sstream>
#include <cstring>
#include <string>

extern "C" {

char* cyz_csv_escape(const char* s) {
    std::ostringstream out;
    out << '"';
    for (const char* p = s; *p; ++p) {
        if (*p == '"') out << "\"\"";
        else out << *p;
    }
    out << '"';
    std::string r = out.str();
    char* o = (char*)malloc(r.size() + 1);
    memcpy(o, r.c_str(), r.size() + 1);
    return o;
}

}
