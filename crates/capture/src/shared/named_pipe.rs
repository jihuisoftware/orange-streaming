use std::io;
use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
pub(super) type Server = NamedPipeServer;
pub(super) type Client = NamedPipeClient;

pub(super) struct Listener {
    name: String,
    pipe: Server,
}
impl Listener {
    fn create(name: &str, first: bool) -> io::Result<Server> {
        ServerOptions::new()
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .in_buffer_size(256)
            .out_buffer_size(128 * 1024)
            .create(name)
    }
    pub async fn bind(name: &str) -> io::Result<Self> {
        let name = format!(r"\\.\pipe\OrangeStreaming-Capture-v1-{name}");
        Ok(Self {
            pipe: Self::create(&name, true)?,
            name,
        })
    }
    pub async fn accept(&mut self) -> io::Result<Option<Server>> {
        let ready = self.pipe.connect().await;
        let pipe = std::mem::replace(&mut self.pipe, Self::create(&self.name, false)?);
        Ok(ready.ok().map(|_| pipe))
    }
}
pub(super) async fn open(name: &str) -> io::Result<Client> {
    ClientOptions::new().open(format!(r"\\.\pipe\OrangeStreaming-Capture-v1-{name}"))
}
pub(super) fn busy(error: &io::Error) -> bool {
    error.raw_os_error() == Some(231) // ERROR_PIPE_BUSY
}
