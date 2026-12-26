//! Bounded local HTTP test servers, shared by the HTTP and native bridge tests.
//!
//! A server accepts exactly `expected` connections. Its `accept` blocks until a
//! client connects, so no sleep synchronizes the server with the client. The
//! connection budget applies only to waiting for connections, never to client
//! compilation, which happens before the client is launched. A server that
//! receives fewer connections than expected is cancelled: a blocked `accept`
//! is woken by one connection to the server's own address, the thread is
//! joined, and the caller receives an error instead of waiting forever.

use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Maximum time a server waits for its expected connections after the caller
/// starts waiting for it. Client compilation is excluded by construction.
pub(crate) const CONNECTION_BUDGET: Duration = Duration::from_secs(60);

/// Bounds the self-connection that wakes a blocked accept, so a full backlog
/// cannot stall cancellation.
const WAKE_TIMEOUT: Duration = Duration::from_secs(1);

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

    /// Waits at most `budget` for every expected connection, then cancels and
    /// joins the server thread whatever the outcome.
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
        self.shutdown();
        outcome
    }

    fn shutdown(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        // Unblocks reads and writes on a connection the handler is serving.
        // The handler registers its stream before checking the cancel flag, so
        // a connection is either shut down here or never handled.
        if let Some(stream) = lock(&self.active).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(thread) = self.thread.take() {
            // Wakes a blocked accept. The woken server sees the cancel flag and
            // exits without handling this connection.
            let _ = TcpStream::connect_timeout(&self.address, WAKE_TIMEOUT);
            let _ = thread.join();
        }
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.shutdown();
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
    for _ in 0..expected {
        let (stream, _) = listener
            .accept()
            .map_err(|error| format!("accept local HTTP connection: {error}"))?;
        // Register before checking the flag: see `shutdown`. A stream that
        // cannot be registered is never handled, so no handler can block
        // unobserved by cancellation.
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
        // Drop the registered clone so the client observes the handler's close.
        *lock(active) = None;
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod negative_controls {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A client that makes fewer requests than the server expects must produce
    /// an error within the budget, with the server joined and no hang.
    #[test]
    fn missing_connection_is_reported_and_joined() {
        let server = LocalServer::spawn(2, |mut stream| {
            let mut request = [0u8; 256];
            let _ = std::io::Read::read(&mut stream, &mut request);
        });
        let address = server.address();
        let mut client = TcpStream::connect(address).expect("connect first client");
        std::io::Write::write_all(&mut client, b"GET / HTTP/1.1\r\n\r\n").expect("send request");
        let error = server
            .join_within(Duration::from_millis(200))
            .expect_err("a missing second connection must fail");
        assert!(
            error.contains("expected 2 connections, received 1"),
            "{error}"
        );
    }

    /// A client that never launches must fail with zero received connections
    /// and must not block the caller.
    #[test]
    fn delayed_start_without_any_client_is_reported_and_joined() {
        let server = LocalServer::spawn(1, |_| {});
        let error = server
            .join_within(Duration::from_millis(200))
            .expect_err("no client connected, so the wait must fail");
        assert!(
            error.contains("expected 1 connections, received 0"),
            "{error}"
        );
    }

    /// A client that starts after the budget has expired is not served: the
    /// server is cancelled and the late connection is refused.
    #[test]
    fn client_starting_after_the_budget_is_not_served() {
        let server = LocalServer::spawn(1, |_| panic!("late client must not be served"));
        let address = server.address();
        let error = server
            .join_within(Duration::from_millis(50))
            .expect_err("the budget expires before the client starts");
        assert!(error.contains("received 0"), "{error}");
        assert!(
            TcpStream::connect(address).is_err(),
            "the cancelled server must not accept later connections"
        );
    }

    /// A connected client that never sends data must not keep the server
    /// blocked in a read: cancellation shuts the active connection down. The
    /// handler sets no read timeout, so only cancellation can end the read.
    #[test]
    fn connected_silent_client_is_cancelled_during_read() {
        let handler_returned = Arc::new(AtomicBool::new(false));
        let returned = Arc::clone(&handler_returned);
        let server = LocalServer::spawn(1, move |mut stream| {
            let mut request = [0u8; 64];
            let _ = std::io::Read::read(&mut stream, &mut request);
            returned.store(true, Ordering::SeqCst);
        });
        let _silent_client = TcpStream::connect(server.address()).expect("connect silent client");
        let started = std::time::Instant::now();
        let error = server
            .join_within(Duration::from_millis(200))
            .expect_err("a silent client cannot satisfy the expected request");
        assert!(error.contains("received 1"), "{error}");
        assert!(
            handler_returned.load(Ordering::SeqCst),
            "the blocked read must be interrupted by cancellation"
        );
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "cancellation must not wait for an unbounded read"
        );
    }

    /// Every expected connection served within the budget succeeds.
    #[test]
    fn expected_connections_within_the_budget_succeed() {
        let server = LocalServer::spawn(2, |_| {});
        let address = server.address();
        for _ in 0..2 {
            let _ = TcpStream::connect(address).expect("connect client");
        }
        server
            .join_within(Duration::from_secs(10))
            .expect("two connections for two expected requests succeed");
    }
}
