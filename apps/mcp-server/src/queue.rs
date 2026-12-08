//! One worker runs the requests, in the order they arrived, from a bounded queue.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};

use rmcp::model::{ClientRequest, JsonRpcMessage};
use rmcp::service::{RoleServer, RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;
use serde_json::Value;
use sim_api::{Api, ApiError, ErrorCode, Request, Response};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Requests that may wait while one runs; more are refused.
const MAX_QUEUED: usize = 32;

struct Job {
    name: String,
    arguments: Value,
    cancellation: CancellationToken,
    reply: oneshot::Sender<Result<Response, ApiError>>,
}

/// The queue in front of the worker that owns the [`Api`].
pub struct Queue(SyncSender<Job>);

impl Queue {
    /// Once `closed` is set, whatever runs or waits is cancelled.
    pub fn start(mut api: Api, closed: Arc<AtomicBool>) -> std::io::Result<Self> {
        let (sender, jobs) = sync_channel::<Job>(MAX_QUEUED);
        std::thread::Builder::new()
            .name("simulation".to_string())
            .spawn(move || {
                for job in jobs {
                    let cancel =
                        || job.cancellation.is_cancelled() || closed.load(Ordering::Relaxed);
                    let outcome = if cancel() {
                        Err(ApiError::new(ErrorCode::Internal, "cancelled"))
                    } else {
                        Request::parse(&job.name, job.arguments)
                            .and_then(|request| api.execute_cancellable(request, &cancel))
                    };
                    // Nobody waits for the reply of a cancelled request.
                    let _ = job.reply.send(outcome);
                }
            })?;
        Ok(Self(sender))
    }

    /// Takes a place in the queue at once; the receiver gets the outcome.
    pub fn submit(
        &self,
        name: String,
        arguments: Value,
        cancellation: CancellationToken,
    ) -> Result<oneshot::Receiver<Result<Response, ApiError>>, ApiError> {
        let (reply, outcome) = oneshot::channel();
        let job = Job {
            name,
            arguments,
            cancellation,
            reply,
        };
        match self.0.try_send(job) {
            Ok(()) => Ok(outcome),
            Err(TrySendError::Full(_)) => Err(ApiError::new(
                ErrorCode::LimitExceeded,
                format!("more than {MAX_QUEUED} requests are already waiting"),
            )
            .with_hint("wait for replies before sending more requests")),
            Err(TrySendError::Disconnected(_)) => Err(stopped()),
        }
    }
}

/// The worker ends only if a request panicked.
pub fn stopped() -> ApiError {
    ApiError::new(ErrorCode::Internal, "an earlier request failed, restart")
}

/// Travels with a tool call until its handler has taken its place in the queue.
#[derive(Clone)]
pub struct Ticket(Arc<Mutex<Option<oneshot::Sender<()>>>>);

impl Ticket {
    /// Lets the next message be read.
    pub fn release(&self) {
        let sender = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        drop(sender);
    }
}

/// The handlers of requests run concurrently, so reading pauses after each tool
/// call until it is queued: that is what keeps the queue in arrival order.
pub struct InOrder<T> {
    inner: T,
    gate: Option<oneshot::Receiver<()>>,
}

impl<T> InOrder<T> {
    pub fn new(inner: T) -> Self {
        Self { inner, gate: None }
    }
}

impl<T: Transport<RoleServer>> Transport<RoleServer> for InOrder<T> {
    type Error = T::Error;

    fn send(
        &mut self,
        item: TxJsonRpcMessage<RoleServer>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        self.inner.send(item)
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleServer>> {
        // Resolves when the ticket is released, or dropped with a call that
        // never reached the handler. Kept across a cancelled `receive`.
        if let Some(gate) = self.gate.as_mut() {
            let _ = gate.await;
            self.gate = None;
        }
        let mut message = self.inner.receive().await?;
        if let JsonRpcMessage::Request(request) = &mut message
            && let ClientRequest::CallToolRequest(call) = &mut request.request
        {
            let (sender, gate) = oneshot::channel();
            call.extensions
                .insert(Ticket(Arc::new(Mutex::new(Some(sender)))));
            self.gate = Some(gate);
        }
        Some(message)
    }

    fn close(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send {
        self.inner.close()
    }
}
