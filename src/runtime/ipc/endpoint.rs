use crate::foundation::config::IpcSettings;
use crate::runtime::protocol::{Request, Response};
use anyhow::{Context as _, Result, ensure};
use core::marker::PhantomData;
use interprocess::ConnectWaitMode;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions};
#[cfg(windows)]
use interprocess::os::windows::local_socket::ListenerOptionsExt as _;
use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufStream};
const MULTIPART_RESPONSE: u32 = 0;
pub(crate) trait Message: Serialize + DeserializeOwned {
    const CAN_FRAGMENT: bool;
}
impl Message for Request {
    const CAN_FRAGMENT: bool = false;
}
impl Message for Response {
    const CAN_FRAGMENT: bool = true;
}
pub(crate) type ClientConnection = Connection<Response, Request>;
pub(crate) type ServerConnection = Connection<Request, Response>;
pub(crate) struct Connection<Incoming, Outgoing> {
    stream: BufStream<LocalSocketStream>,
    max_frame_bytes: usize,
    messages: PhantomData<fn(Outgoing) -> Incoming>,
}
impl<Incoming: Message, Outgoing: Message> Connection<Incoming, Outgoing> {
    pub(crate) fn new(stream: LocalSocketStream, settings: &IpcSettings) -> Self {
        Self {
            stream: BufStream::new(stream),
            max_frame_bytes: settings.max_frame_bytes,
            messages: PhantomData,
        }
    }
    pub(crate) async fn send(&mut self, value: Outgoing) -> Result<()> {
        let data = rmp_serde::to_vec(&value).context("failed to encode IPC message")?;
        drop(value);
        self.write_message(&data)
            .await
            .context("failed to send IPC message")
    }
    async fn write_message(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > self.max_frame_bytes {
            ensure!(
                Outgoing::CAN_FRAGMENT,
                "IPC request exceeds the frame limit"
            );
            self.stream.write_u32(MULTIPART_RESPONSE).await?;
            self.stream.write_u64(u64::try_from(data.len())?).await?;
        }
        for frame in data.chunks(self.max_frame_bytes) {
            self.stream.write_u32(u32::try_from(frame.len())?).await?;
            self.stream.write_all(frame).await?;
        }
        self.stream.flush().await?;
        Ok(())
    }
    pub(crate) async fn receive(&mut self) -> Result<Incoming> {
        self.receive_or_eof()
            .await?
            .context("IPC stream ended before a message was received")
    }
    pub(crate) async fn receive_or_eof(&mut self) -> Result<Option<Incoming>> {
        let buffered = self
            .stream
            .fill_buf()
            .await
            .context("failed to read IPC stream")?;
        if buffered.is_empty() {
            return Ok(None);
        }
        let header = self.read_header().await?;
        let (total, first) = if header == MULTIPART_RESPONSE {
            ensure!(
                Incoming::CAN_FRAGMENT,
                "IPC requests must use a single frame"
            );
            let size = self
                .stream
                .read_u64()
                .await
                .context("incomplete IPC response length")?;
            let length = u64::from(self.read_header().await?);
            ensure!(
                length != 0 && length < size,
                "invalid initial IPC frame length {length} for {size} bytes"
            );
            (size, length)
        } else {
            (u64::from(header), u64::from(header))
        };
        let capacity = usize::try_from(total).context("IPC message length overflow")?;
        let mut data = Vec::new();
        data.try_reserve_exact(capacity)
            .context("failed to allocate IPC message")?;
        self.read_body(&mut data, first).await?;
        let mut remaining = total - first;
        while remaining != 0 {
            let length = u64::from(self.read_header().await?);
            let expected = first.min(remaining);
            ensure!(
                length == expected,
                "expected {expected} bytes in IPC continuation frame, got {length}"
            );
            self.read_body(&mut data, length).await?;
            remaining -= length;
        }
        let message = rmp_serde::from_slice(&data).context("failed to decode IPC message")?;
        Ok(Some(message))
    }
    async fn read_header(&mut self) -> Result<u32> {
        let length = self
            .stream
            .read_u32()
            .await
            .context("incomplete IPC frame header")?;
        ensure!(
            usize::try_from(length)? <= self.max_frame_bytes,
            "IPC frame length {length} exceeds the frame limit"
        );
        Ok(length)
    }
    async fn read_body(&mut self, data: &mut Vec<u8>, length: u64) -> Result<()> {
        let mut frame = (&mut self.stream).take(length);
        while frame.limit() != 0 {
            let read = frame
                .read_buf(data)
                .await
                .context("failed to read IPC frame")?;
            ensure!(read != 0, "truncated IPC frame body");
        }
        Ok(())
    }
}
pub(crate) fn listener(service_name: &str, settings: &IpcSettings) -> Result<LocalSocketListener> {
    #[cfg(unix)]
    let _settings = settings;
    let name = socket_name(service_name)?;
    let options = ListenerOptions::new().name(name).try_overwrite(true);
    #[cfg(windows)]
    let secured = options.security_descriptor(super::object_security::descriptor(settings)?);
    #[cfg(unix)]
    let secured = options;
    secured
        .create_tokio()
        .context("failed to listen on daemon IPC socket")
}
pub(crate) async fn connect(
    service_name: &str,
    settings: &IpcSettings,
) -> Result<ClientConnection> {
    let name = socket_name(service_name)?;
    let stream = interprocess::local_socket::ConnectOptions::new()
        .name(name)
        .wait_mode(ConnectWaitMode::Timeout(settings.setup_timeout()?))
        .connect_tokio()
        .await
        .with_context(|| format!("daemon is not running on IPC service {service_name}"))?;
    Ok(Connection::new(stream, settings))
}
pub(crate) fn lock_name(service_name: &str, kind: &str) -> String {
    format!(
        "functerm-{kind}-{}",
        blake3::hash(service_name.as_bytes()).to_hex()
    )
}
fn socket_name(service_name: &str) -> Result<interprocess::local_socket::Name<'static>> {
    lock_name(service_name, "ipc")
        .to_ns_name::<GenericNamespaced>()
        .context("failed to create daemon socket name")
}
