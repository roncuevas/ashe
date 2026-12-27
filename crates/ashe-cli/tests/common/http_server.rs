//! Bounded local HTTP test servers, shared by the HTTP and native bridge tests.
//!
//! A server accepts exactly `expected` connections from a non-blocking listener
//! and checks a cancellation flag between attempts, so `accept` never blocks
//! past cancellation. Every accepted connection gets read and write timeouts,
//! so a handler cannot block indefinitely even if shutting its socket down
//! fails. Cancellation shuts down the active connection and waits on one global
//! deadline; the thread is joined only after it has finished. The connection
//! budget covers waiting for connections only. Client compilation happens
//! before launch and is never counted.

use std::io::ErrorKind;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Maximum time a server waits for its expected connections.
pub(crate) const CONNECTION_BUDGET: Duration = Duration::from_secs(60);

/// One global deadline for cancelling a server. Retries reuse it and never
/// restart it. It exceeds the longest simulated handler delay in these tests.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(15);

/// Interval at which a waiting thread re-checks its cancel flag and the thread
/// state. It is a cancellation check, not a synchronization point.
const POLL: Duration = Duration::from_millis(2);

/// Read and write timeout applied to every accepted connection.
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// A point in time shared by all retries of one wait.
#[derive(Clone, Copy)]
pub(crate) struct Deadline(Instant);

impl Deadline {
    pub(crate) fn after(budget: Duration) -> Self {
        Self(Instant::now() + budget)
    }

    pub(crate) fn remaining(&self) -> Duration {
        self.0.saturating_duration_since(Instant::now())
    }

    pub(crate) fn expired(&self) -> bool {
        self.remaining().is_zero()
    }
}

pub(crate) struct LocalServer {
    address: SocketAddr,
    expected: usize,
    accepted: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    active: Arc<Mutex<Option<TcpStream>>>,
    done: mpsc::Receiver<Result<(), String>>,
    thread: Option<JoinHandle<()>>,
}

impl LocalServer {
    /// Binds a loopback listener and serves exactly `expected` connections,
    /// passing each accepted stream to `handle`.
    pub(crate) fn spawn<F>(expected: usize, mut handle: F) -> Self
    where
        F: FnMut(TcpStream) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test HTTP server");
        listener
            .set_nonblocking(true)
            .expect("set local test HTTP listener non-blocking");
        let address = listener
            .local_addr()
            .expect("read local test HTTP server address");
        let accepted = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let active = Arc::new(Mutex::new(None));
        let (done_sender, done) = mpsc::channel();
        let thread = {
            let accepted = Arc::clone(&accepted);
            let cancel = Arc::clone(&cancel);
            let active = Arc::clone(&active);
            thread::spawn(move || {
                let outcome = serve(
                    &listener,
                    expected,
                    &accepted,
                    &cancel,
                    &active,
                    &mut handle,
                );
                let _ = done_sender.send(outcome);
            })
        };
        Self {
            address,
            expected,
            accepted,
            cancel,
            active,
            done,
            thread: Some(thread),
        }
    }

    pub(crate) fn address(&self) -> SocketAddr {
        self.address
    }

    /// Waits for every expected connection, bounded by `CONNECTION_BUDGET`.
    pub(crate) fn join(self) -> Result<(), String> {
        self.join_within(CONNECTION_BUDGET)
    }

    /// Waits at most `budget` for every expected connection, then cancels the
    /// server and returns once its thread has finished or the shutdown deadline
    /// has passed.
    pub(crate) fn join_within(mut self, budget: Duration) -> Result<(), String> {
        let outcome = match self.done.recv_timeout(budget) {
            Ok(outcome) => outcome,
            Err(RecvTimeoutError::Timeout) => Err(format!(
                "expected {} connections, received {} within {budget:?}",
                self.expected,
                self.accepted.load(Ordering::SeqCst)
            )),
            Err(RecvTimeoutError::Disconnected) => {
                Err("server thread ended without reporting its outcome".to_owned())
            }
        };
        let stopped = self.shutdown();
        combine_outcomes(outcome, stopped)
    }

    /// Cancels the server, shuts down its active connection, and joins the
    /// thread once it has finished. A thread that does not finish within
    /// `SHUTDOWN_BUDGET` is reported and left detached: this is a failure path
    /// and never the normal way to stop a server.
    fn shutdown(&mut self) -> Result<(), String> {
        self.cancel.store(true, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        let deadline = Deadline::after(SHUTDOWN_BUDGET);
        while !thread.is_finished() {
            // A stream registered after this call is handled by the cancel check
            // in `serve`, so repeated calls cover the registration race.
            cancel_active(&self.active);
            if deadline.expired() {
                return Err(format!(
                    "local HTTP server thread did not finish within {SHUTDOWN_BUDGET:?} of cancellation"
                ));
            }
            thread::sleep(POLL);
        }
        thread
            .join()
            .map_err(|_| "local HTTP server thread panicked".to_owned())
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Shuts down the registered connection, ignoring errors such as a connection
/// the peer already closed.
fn cancel_active(active: &Mutex<Option<TcpStream>>) {
    if let Some(stream) = lock(active).take() {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

fn serve<F>(
    listener: &TcpListener,
    expected: usize,
    accepted: &AtomicUsize,
    cancel: &AtomicBool,
    active: &Mutex<Option<TcpStream>>,
    handle: &mut F,
) -> Result<(), String>
where
    F: FnMut(TcpStream),
{
    while accepted.load(Ordering::SeqCst) < expected {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled before every expected connection arrived".to_owned());
        }
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(POLL);
                continue;
            }
            Err(error) => return Err(format!("accept local HTTP connection: {error}")),
        };
        // Accepted sockets inherit the listener's non-blocking mode.
        stream
            .set_nonblocking(false)
            .map_err(|error| format!("set accepted connection blocking: {error}"))?;
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .map_err(|error| format!("set accepted connection read timeout: {error}"))?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .map_err(|error| format!("set accepted connection write timeout: {error}"))?;
        // Register before checking the flag, so cancellation either shuts this
        // connection down or the check below refuses to handle it.
        let registered = stream
            .try_clone()
            .map_err(|error| format!("register local HTTP connection: {error}"))?;
        *lock(active) = Some(registered);
        if cancel.load(Ordering::SeqCst) {
            *lock(active) = None;
            return Err("cancelled before every expected connection arrived".to_owned());
        }
        accepted.fetch_add(1, Ordering::SeqCst);
        handle(stream);
        *lock(active) = None;
    }
    Ok(())
}

/// Combines the wait outcome with the shutdown result. When both fail, both
/// messages are kept, so a shutdown failure cannot hide the original error.
fn combine_outcomes(
    outcome: Result<(), String>,
    stopped: Result<(), String>,
) -> Result<(), String> {
    match (outcome, stopped) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(error), Err(shutdown)) => Err(format!("{error}; shutdown also failed: {shutdown}")),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod negative_controls {
    use super::*;

    /// A client that makes fewer requests than the server expects must produce
    /// an error within the budget, with the server joined and no hang.
    #[test]
    fn missing_connection_is_reported_and_joined() {
        let server = LocalServer::spawn(2, |mut stream| {
            let mut request = [0u8; 256];
            let _ = std::io::Read::read(&mut stream, &mut request);
        });
        let mut client = TcpStream::connect(server.address()).expect("connect first client");
        std::io::Write::write_all(&mut client, b"GET / HTTP/1.1\r\n\r\n").expect("send request");
        let probe = Arc::clone(&server.active);
        let error = server
            .join_within(Duration::from_millis(200))
            .expect_err("a missing second connection must fail");
        assert!(
            error.contains("expected 2 connections, received 1"),
            "{error}"
        );
        assert_eq!(
            Arc::strong_count(&probe),
            1,
            "thread must have released its slot"
        );
    }

    /// A client that never launches fails with zero connections and returns.
    #[test]
    fn delayed_start_without_any_client_is_reported_and_joined() {
        let server = LocalServer::spawn(1, |_| {});
        let probe = Arc::clone(&server.active);
        let started = Instant::now();
        let error = server
            .join_within(Duration::from_millis(200))
            .expect_err("no client connected, so the wait must fail");
        assert!(
            error.contains("expected 1 connections, received 0"),
            "{error}"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(Arc::strong_count(&probe), 1);
    }

    /// Cancellation during `accept` terminates a server with no clients at all,
    /// and the thread is joined before the caller returns.
    #[test]
    fn cancellation_during_accept_terminates_without_clients() {
        let server = LocalServer::spawn(1, |_| panic!("no client may be served"));
        let address = server.address();
        let probe = Arc::clone(&server.active);
        let started = Instant::now();
        server
            .join_within(Duration::from_millis(50))
            .expect_err("the budget expires before any client connects");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(Arc::strong_count(&probe), 1);
        match observe_late_client(address, IO_TIMEOUT) {
            LateClient::Refused | LateClient::ResetOrClosed => {}
            other => panic!("the cancelled server must not accept later connections: {other:?}"),
        }
    }

    /// A late client is refused after cancellation, not served.
    #[test]
    fn client_starting_after_the_budget_is_not_served() {
        let server = LocalServer::spawn(1, |_| panic!("late client must not be served"));
        let address = server.address();
        let join_error = server
            .join_within(Duration::from_millis(50))
            .expect_err("the budget expires before the client starts");
        match observe_late_client(address, IO_TIMEOUT) {
            LateClient::Refused | LateClient::ResetOrClosed => {}
            other => panic!(
                "late client was {other:?}, not refused; {}",
                late_connection_report(address, &join_error)
            ),
        }
    }

    /// What a client that connects after cancellation observes.
    #[derive(Debug, PartialEq, Eq)]
    enum LateClient {
        /// The kernel refused the connection: nothing listens on the port.
        Refused,
        /// The connection was reset or closed before any response.
        ResetOrClosed,
        /// The connection stayed open without a response until the timeout, so
        /// a listener is still accepting it.
        StillAccepting,
        /// The server answered, so its handler ran.
        Served,
    }

    /// Connects, sends a request, and classifies the reply. A reset or EOF means
    /// nothing answers the port. A descriptor copied into a child between `fork`
    /// and `exec` keeps the socket alive only until that child executes, so it
    /// shows up as a reset, not an answer. Only an open listener or a response
    /// is a failure.
    fn observe_late_client(address: SocketAddr, timeout: Duration) -> LateClient {
        let Ok(stream) = TcpStream::connect(address) else {
            return LateClient::Refused;
        };
        classify_connected_client(stream, timeout)
    }

    /// Classifies a client that already connected, as `observe_late_client` does.
    fn classify_connected_client(mut stream: TcpStream, timeout: Duration) -> LateClient {
        // The peer may reset the connection before the timeout is set; macOS then
        // rejects the option with EINVAL. That is the same reset as a read error.
        if stream.set_read_timeout(Some(timeout)).is_err() {
            return LateClient::ResetOrClosed;
        }
        // A failed write means the peer already reset the connection; the read
        // below reports that reset.
        let _ = std::io::Write::write_all(&mut stream, b"GET / HTTP/1.1\r\n\r\n");
        let mut byte = [0u8; 1];
        match std::io::Read::read(&mut stream, &mut byte) {
            Ok(0) => LateClient::ResetOrClosed,
            Ok(_) => LateClient::Served,
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                LateClient::StillAccepting
            }
            Err(_) => LateClient::ResetOrClosed,
        }
    }

    /// Positive control: a listener that stays open accepts the connection and
    /// never answers, so the classification must report a live listener.
    #[test]
    fn positive_control_open_listener_is_still_accepting() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind control listener");
        let address = listener.local_addr().expect("control address");
        let observed = observe_late_client(address, Duration::from_millis(200));
        drop(listener);
        assert_eq!(observed, LateClient::StillAccepting);
    }

    /// Writes the release byte to a control child, once, on release or unwind,
    /// so a failing test cannot leave the child blocked before exec.
    struct ControlGate(Option<std::io::PipeWriter>);

    impl ControlGate {
        fn release(&mut self) {
            if let Some(mut writer) = self.0.take() {
                let _ = std::io::Write::write_all(&mut writer, b"g");
            }
        }
    }

    impl Drop for ControlGate {
        fn drop(&mut self) {
            self.release();
        }
    }

    /// Positive control for the observed race: a child copies the listener
    /// between `fork` and `exec` and waits there. The parent closes its listener,
    /// connects, and only then releases the child. The child executes, its copy
    /// closes, and the connected client sees a reset. No timed sleep orders these
    /// steps: each one waits for the previous step's notice.
    #[test]
    fn positive_control_copied_descriptor_is_a_reset_not_an_answer() {
        use std::os::unix::process::CommandExt;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind control listener");
        let address = listener.local_addr().expect("control address");
        // The child runs in its own process, so both notices travel by pipe.
        let (mut notice_reader, notice_writer) = std::io::pipe().expect("control notice pipe");
        let (mut gate_reader, gate_writer) = std::io::pipe().expect("control gate pipe");
        let mut gate = ControlGate(Some(gate_writer));
        let spawner = thread::spawn(move || {
            let mut command = std::process::Command::new("sleep");
            command
                .arg("1")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            // SAFETY: the hook runs in the forked child before exec. It performs
            // one write, one blocking read, and allocates nothing and takes no lock.
            unsafe {
                command.pre_exec(move || {
                    let _ = std::io::Write::write_all(&mut &notice_writer, b"f");
                    // Blocks until the parent writes the release byte.
                    let mut release = [0u8; 1];
                    let _ = std::io::Read::read(&mut gate_reader, &mut release);
                    Ok(())
                });
            }
            let mut child = command.spawn().expect("spawn control child");
            let _ = child.wait();
        });
        // A reader thread delivers the fork notice, so the wait can time out.
        let (notice, forked) = mpsc::channel();
        thread::spawn(move || {
            let mut byte = [0u8; 1];
            let read = std::io::Read::read(&mut notice_reader, &mut byte);
            let _ = notice.send(read.is_ok_and(|count| count == 1));
        });
        let forked = forked
            .recv_timeout(IO_TIMEOUT)
            .expect("control child reported its fork within the budget");
        assert!(forked, "control child must write its fork notice");
        drop(listener);
        let connected = TcpStream::connect(address)
            .expect("the copied descriptor still accepts while the child waits");
        // Release the child: it now executes and closes its copy of the listener.
        // The child also holds a copy of the gate's write end, so release is an
        // explicit byte, not end-of-file. The guard releases on unwind too.
        gate.release();
        let observed = classify_connected_client(connected, IO_TIMEOUT);
        spawner.join().expect("control spawner");
        assert_eq!(observed, LateClient::ResetOrClosed);
    }

    /// Describes a late connection that succeeded after cancellation. It runs
    /// only on the failure path and reads no state the test relies on, so it
    /// cannot change the outcome.
    ///
    /// It records observations, not a cause. The result of a probe `bind` to
    /// the same address, the `join_within` result, and the listening sockets
    /// on the port (which identify the process) are reported as they are. The
    /// open question is whether the accepted connection came from a listener
    /// still open after cancellation or from a socket that reused the port.
    fn late_connection_report(address: SocketAddr, join_error: &str) -> String {
        let probe = match TcpListener::bind(address) {
            Ok(listener) => {
                drop(listener);
                "bind succeeded".to_owned()
            }
            Err(error) => format!("bind failed with {:?}", error.kind()),
        };
        format!(
            "late connection to {address} was accepted after cancellation; \
             join: {join_error}; probe: {probe}; listening sockets on the port: {}",
            listening_sockets(
                "lsof",
                &["-nP", &format!("-iTCP:{}", address.port()), "-sTCP:LISTEN"],
                LSOF_BUDGET,
            )
        )
    }

    /// Budget for the diagnostic `lsof` call. A failure report must not block
    /// on the tool, so the call is killed when the budget expires.
    const LSOF_BUDGET: Duration = Duration::from_secs(2);

    /// The listening sockets on `port`, from `program` (`lsof` in the test).
    /// The result is always a note: the output, or why it is unavailable.
    /// The original test failure is kept by the caller, not by this note.
    fn listening_sockets(program: &str, args: &[&str], budget: Duration) -> String {
        let mut child = match std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => return format!("{program} unavailable ({error})"),
        };
        let deadline = Instant::now() + budget;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => {
                    return match child.wait_with_output() {
                        Ok(output) => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
                        Err(error) => format!("{program} output unreadable ({error})"),
                    };
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return format!("{program} timed out after {budget:?}");
                }
                Err(error) => return format!("{program} wait failed ({error})"),
            }
        }
    }

    /// The report states what the probe observed, for a held port and a freed
    /// one, without assigning a cause.
    #[test]
    fn late_connection_report_states_the_probe_result() {
        let held = TcpListener::bind("127.0.0.1:0").expect("bind a held port");
        let held_address = held.local_addr().expect("held address");
        let reported = late_connection_report(held_address, "finished");
        assert!(
            reported.contains("bind failed with AddrInUse"),
            "{reported}"
        );
        assert!(reported.contains("join: finished"), "{reported}");
        drop(held);
        let free = TcpListener::bind("127.0.0.1:0").expect("bind a free port");
        let free_address = free.local_addr().expect("free address");
        drop(free);
        // Another socket may take a freed port at any moment, so this case only
        // checks that the report states a probe result, not which one.
        let reported = late_connection_report(free_address, "finished");
        assert!(reported.contains("probe: bind "), "{reported}");
        assert!(!reported.contains("port reuse"), "{reported}");
    }

    /// A connected client that never sends data cannot keep the handler in a
    /// read after cancellation. The client observes the close.
    #[test]
    fn connected_silent_client_is_cancelled_during_read() {
        let handler_returned = Arc::new(AtomicBool::new(false));
        let returned = Arc::clone(&handler_returned);
        let server = LocalServer::spawn(1, move |mut stream| {
            let mut request = [0u8; 64];
            let _ = std::io::Read::read(&mut stream, &mut request);
            returned.store(true, Ordering::SeqCst);
        });
        let mut silent = TcpStream::connect(server.address()).expect("connect silent client");
        silent
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set silent client read timeout");
        let probe = Arc::clone(&server.active);
        let started = Instant::now();
        server
            .join_within(Duration::from_millis(200))
            .expect_err("a silent client cannot satisfy the expected request");
        assert!(handler_returned.load(Ordering::SeqCst));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(Arc::strong_count(&probe), 1);
        let mut buffer = [0u8; 16];
        let observed = std::io::Read::read(&mut silent, &mut buffer);
        assert!(
            matches!(observed, Ok(0)),
            "the client must see the server's close, got {observed:?}"
        );
    }

    /// Stopping a connection that the peer has already closed never fails and
    /// never blocks, so a shutdown error cannot stall cancellation.
    #[test]
    fn cancelling_an_already_closed_connection_is_harmless() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let client = TcpStream::connect(address).expect("connect");
        let (server_side, _) = listener.accept().expect("accept");
        let slot = Mutex::new(Some(server_side.try_clone().expect("clone")));
        drop(client);
        // The peer's close may already have reset the socket, so this shutdown
        // can fail with NotConnected. Cancellation must tolerate that failure.
        let _ = server_side.shutdown(Shutdown::Both);
        cancel_active(&slot);
        cancel_active(&slot);
        assert!(lock(&slot).is_none());
    }

    /// A deadline is computed once and never re-arms. Zero budgets are already
    /// expired, so retries observe the same exhausted budget.
    #[test]
    fn global_deadline_is_not_restarted_by_retries() {
        let deadline = Deadline::after(Duration::ZERO);
        assert!(deadline.expired());
        assert_eq!(deadline.remaining(), Duration::ZERO);
        let later = Deadline::after(Duration::from_secs(60));
        let first = later.remaining();
        let second = later.remaining();
        assert!(second <= first, "remaining time must never grow");
    }

    /// Every expected connection served within the budget succeeds, and the
    /// thread releases its connection slot.
    #[test]
    fn expected_connections_within_the_budget_succeed() {
        let server = LocalServer::spawn(2, |_| {});
        let address = server.address();
        for _ in 0..2 {
            let _ = TcpStream::connect(address).expect("connect client");
        }
        let probe = Arc::clone(&server.active);
        server
            .join_within(Duration::from_secs(10))
            .expect("two connections for two expected requests succeed");
        assert_eq!(Arc::strong_count(&probe), 1);
    }

    /// A missing diagnostic tool yields a note, not a panic or a hang.
    #[test]
    fn a_missing_listing_tool_is_reported_as_a_note() {
        let note = listening_sockets("ashe-no-such-diagnostic-tool", &[], LSOF_BUDGET);
        assert!(
            note.starts_with("ashe-no-such-diagnostic-tool unavailable"),
            "{note}"
        );
    }

    /// A tool that does not finish within the budget is killed and reported.
    #[test]
    fn a_listing_tool_that_overruns_its_budget_is_killed_and_reported() {
        let started = Instant::now();
        let note = listening_sockets("sleep", &["5"], Duration::from_millis(100));
        assert!(note.contains("timed out"), "{note}");
        assert!(started.elapsed() < Duration::from_secs(10), "bounded wait");
    }

    /// Both failures are kept: a shutdown error cannot hide the wait error.
    #[test]
    fn a_shutdown_error_does_not_hide_the_wait_error() {
        let combined = combine_outcomes(
            Err("expected 1 connections".to_owned()),
            Err("did not finish".to_owned()),
        )
        .expect_err("two failures stay a failure");
        assert!(combined.contains("expected 1 connections"), "{combined}");
        assert!(combined.contains("did not finish"), "{combined}");
    }

    /// A single failure keeps its own message, and success stays success.
    #[test]
    fn single_outcomes_are_reported_unchanged() {
        assert_eq!(
            combine_outcomes(Err("wait".to_owned()), Ok(())),
            Err("wait".to_owned())
        );
        assert_eq!(
            combine_outcomes(Ok(()), Err("shutdown".to_owned())),
            Err("shutdown".to_owned())
        );
        assert_eq!(combine_outcomes(Ok(()), Ok(())), Ok(()));
    }
}
