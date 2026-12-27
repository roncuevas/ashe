#include <charconv>
#include <cstdio>
#include <vector>
#include <chrono>
int main() {
    FILE *in = fopen("doubles.bin", "rb"); std::vector<double> v; double x;
    while (fread(&x, 8, 1, in) == 1) v.push_back(x); fclose(in);
    FILE *out = fopen("tochars.txt", "w"); char buf[64];
    auto t0 = std::chrono::steady_clock::now();
    for (double d : v) { auto r = std::to_chars(buf, buf + 63, d, std::chars_format::scientific); *r.ptr = 0; fprintf(out, "%s\n", buf); }
    auto t1 = std::chrono::steady_clock::now(); fclose(out);
    fprintf(stderr, "to_chars %zu values: %.3fs\n", v.size(), std::chrono::duration<double>(t1 - t0).count());
}
