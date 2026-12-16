#include <coroutine>
#include <cstdio>
#include <utility>

struct Task {
  struct promise_type;
  using Handle = std::coroutine_handle<promise_type>;

  explicit Task(Handle coroutine) noexcept : coroutine(coroutine) {}
  Task(Task&& other) noexcept : coroutine(std::exchange(other.coroutine, {})) {}
  Task(const Task&) = delete;
  ~Task() {
    if (coroutine) coroutine.destroy();
  }
  void resume() { coroutine.resume(); }

  struct promise_type {
    Task get_return_object() noexcept { return Task{Handle::from_promise(*this)}; }
    std::suspend_never initial_suspend() noexcept { return {}; }
    std::suspend_always final_suspend() noexcept { return {}; }
    void return_void() noexcept {}
    void unhandled_exception() noexcept {}
  };

  Handle coroutine;
};

struct OneSuspend {
  bool await_ready() const noexcept { return false; }
  void await_suspend(std::coroutine_handle<>) const noexcept {}
  void await_resume() const noexcept {}
};

struct Tracked {
  ~Tracked() { std::puts("dropped"); }
};

Task work(int value) {
  Tracked tracked;
  co_await OneSuspend{};
  if (value != 42) __builtin_trap();
  std::puts("resumed");
}

int main() {
  {
    auto cancelled = work(0);
  }
  auto task = work(42);
  task.resume();
}
