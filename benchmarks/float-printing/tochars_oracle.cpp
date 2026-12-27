// Timed loop converts into a reused buffer and sums lengths; output is written
// in a separate, untimed pass. Same boundary as ryu_bench.c and rust_format_oracle.rs.
#include <charconv>
#include <cstdio>
#include <vector>
#include <chrono>
int main() {
    FILE *in = fopen("doubles.bin", "rb"); std::vector<double> v; double x;
    while (fread(&x, 8, 1, in) == 1) v.push_back(x); fclose(in);
    char buf[64]; volatile size_t sink = 0;
    auto t0 = std::chrono::steady_clock::now();
    for (double d : v) { auto r = std::to_chars(buf, buf + 63, d, std::chars_format::scientific); sink += (size_t)(r.ptr - buf); }
    auto t1 = std::chrono::steady_clock::now();
    FILE *out = fopen("tochars.txt", "w");
    for (double d : v) { auto r = std::to_chars(buf, buf + 63, d, std::chars_format::scientific); *r.ptr = 0; fprintf(out, "%s\n", buf); }
    fclose(out);
    fprintf(stderr, "to_chars %zu values: %.3fs (sink=%zu)\n", v.size(), std::chrono::duration<double>(t1 - t0).count(), (size_t)sink);
}
