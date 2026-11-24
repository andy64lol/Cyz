#include <cstdlib>
#include <cstring>
#include <sstream>

extern "C" {

char* cyz_json_quote(const char* s) {
    std::ostringstream out;
    out << '"';
    for (const char* p = s; *p; ++p) {
        switch (*p) {
            case '"': out << "\\\""; break;
            case '\\': out << "\\\\"; break;
            case '\n': out << "\\n"; break;
            case '\r': out << "\\r"; break;
            case '\t': out << "\\t"; break;
            default: out << *p; break;
        }
    }
    out << '"';
    std::string r = out.str();
    char* o = (char*)std::malloc(r.size() + 1);
    std::memcpy(o, r.c_str(), r.size() + 1);
    return o;
}

}