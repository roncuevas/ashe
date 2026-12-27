use std::process::Command;

use super::{BuiltFile, NEXT_FILE_ID, Ordering, fs};

pub(crate) fn assert_sanitizers_detect_intentional_faults() {
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
    let stem = std::env::temp_dir().join(format!(
        "ashe-sanitizer-control-{}-{id}",
        std::process::id()
    ));
    let source_path = stem.with_extension("c");
    let executable_path = stem.with_extension(std::env::consts::EXE_EXTENSION);
    let _source_file = BuiltFile(source_path.clone());
    let _executable_file = BuiltFile(executable_path.clone());
    let cases = [
        (
            "address",
            "#include <stdlib.h>\nint main(void) { volatile int *p = malloc(sizeof(int)); *p = 1; free((void *)p); return *p; }\n",
            "ERROR: AddressSanitizer",
        ),
        (
            "undefined",
            "#include <limits.h>\nint main(void) { volatile int value = INT_MAX; return value + 1; }\n",
            "runtime error: signed integer overflow",
        ),
        (
            "thread",
            "#include <pthread.h>\nstatic volatile int value; static int ready, go; static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t changed = PTHREAD_COND_INITIALIZER; static void *run(void *p) { (void)p; pthread_mutex_lock(&lock); ready++; pthread_cond_broadcast(&changed); while (!go) pthread_cond_wait(&changed, &lock); pthread_mutex_unlock(&lock); value++; return 0; } int main(void) { pthread_t a, b; pthread_create(&a, 0, run, 0); pthread_create(&b, 0, run, 0); pthread_mutex_lock(&lock); while (ready < 2) pthread_cond_wait(&changed, &lock); go = 1; pthread_cond_broadcast(&changed); pthread_mutex_unlock(&lock); pthread_join(a, 0); pthread_join(b, 0); return 0; }\n",
            "ThreadSanitizer: data race",
        ),
    ];

    for (sanitizer, source, expected_diagnostic) in cases {
        fs::write(&source_path, source).expect("write isolated sanitizer control");
        let compile = Command::new("clang")
            .args(["-g", "-O1"])
            .arg(format!("-fsanitize={sanitizer}"))
            .arg("-fno-omit-frame-pointer")
            .args((sanitizer == "thread").then_some("-pthread"))
            .arg(&source_path)
            .arg("-o")
            .arg(&executable_path)
            .output()
            .expect("compile intentional sanitizer control");
        assert!(
            compile.status.success(),
            "could not compile the {sanitizer} positive control: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let output = Command::new(&executable_path)
            .env("ASAN_OPTIONS", "halt_on_error=1")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .env("TSAN_OPTIONS", "halt_on_error=1")
            .output()
            .expect("run intentional sanitizer control");
        let diagnostics = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success() && diagnostics.contains(expected_diagnostic),
            "{sanitizer} positive control was not detected: exit={}, diagnostics={diagnostics}",
            output.status
        );
    }
}
