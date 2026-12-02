use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{
    path::Path,
    process::{Command, Stdio},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::watch,
};
use tokio_native_tls::{
    TlsAcceptor,
    native_tls::{Identity, TlsAcceptor as NativeAcceptor},
};

fn ssl(dir: &Path, args: &[&str]) {
    let out =
        Command::new(std::env::var_os("ORANGE_TEST_OPENSSL").unwrap_or_else(|| "openssl".into()))
            .current_dir(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
    assert!(
        out.status.success(),
        "OpenSSL: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
pub fn authority(dir: &Path, id: &str) {
    ssl(
        dir,
        &[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-noenc",
            "-sha256",
            "-days",
            "1",
            "-subj",
            &format!("/CN=Orange local test {id}"),
            "-addext",
            "basicConstraints=critical,CA:true",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            &format!("{id}.key"),
            "-out",
            &format!("{id}.pem"),
        ],
    );
}
pub fn identity(dir: &Path, name: &str, dns: &str, ca: &str, serial: &str) -> TlsAcceptor {
    ssl(
        dir,
        &[
            "req",
            "-new",
            "-newkey",
            "rsa:2048",
            "-noenc",
            "-subj",
            &format!("/CN={dns}"),
            "-out",
            &format!("{name}.csr"),
            "-keyout",
            &format!("{name}.key"),
        ],
    );
    let ext = format!("{name}.ext");
    std::fs::write(dir.join(&ext),format!("basicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:{dns}\n")).unwrap();
    ssl(
        dir,
        &[
            "x509",
            "-req",
            "-days",
            "1",
            "-sha256",
            "-in",
            &format!("{name}.csr"),
            "-CA",
            &format!("{ca}.pem"),
            "-CAkey",
            &format!("{ca}.key"),
            "-set_serial",
            serial,
            "-extfile",
            &ext,
            "-out",
            &format!("{name}.pem"),
        ],
    );
    ssl(
        dir,
        &[
            "pkcs12",
            "-export",
            "-in",
            &format!("{name}.pem"),
            "-inkey",
            &format!("{name}.key"),
            "-out",
            &format!("{name}.p12"),
            "-passout",
            "pass:local-test-only",
        ],
    );
    let id = Identity::from_pkcs12(
        &std::fs::read(dir.join(format!("{name}.p12"))).unwrap(),
        "local-test-only",
    )
    .unwrap();
    NativeAcceptor::new(id).unwrap().into()
}
pub struct Listener {
    pub server: String,
    pub mode: watch::Sender<usize>,
    pub attempts: Arc<[AtomicUsize; 3]>,
    pub media: Arc<[AtomicUsize; 3]>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Listener {
    pub async fn open(certificates: &Arc<[TlsAcceptor; 3]>, backend: std::net::SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!(
            "rtmps://localhost:{}/live",
            listener.local_addr().unwrap().port()
        );
        let (mode, current) = watch::channel(0usize);
        let attempts = Arc::new([const { AtomicUsize::new(0) }; 3]);
        let counts = attempts.clone();
        let media = Arc::new([const { AtomicUsize::new(0) }; 3]);
        let decrypted = media.clone();
        let certs = certificates.clone();
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    Some(_)=connections.join_next()=>{},
                    result=listener.accept()=>{
                        let Ok((socket,_))=result else{break};
                        let mut current=current.clone();
                        let selected=*current.borrow_and_update();
                        counts[selected].fetch_add(1,Ordering::SeqCst);
                        let accept=certs[selected].clone();
                        let decrypted=decrypted.clone();
                        connections.spawn(async move{
                            tokio::select!{
                                _=current.changed()=>{},
                                _=relay(accept,socket,backend,&decrypted[selected])=>{}
                            }
                        });
                    }
                }
            }
        });
        Self {
            server,
            mode,
            attempts,
            media,
            task,
        }
    }
}
async fn relay(
    accept: TlsAcceptor,
    socket: tokio::net::TcpStream,
    backend: std::net::SocketAddr,
    applications: &AtomicUsize,
) {
    let Ok(mut tls) = accept.accept(socket).await else {
        return;
    };
    // A completed server handshake alone doesn't prove the client trusted its peer.
    let mut first = [0u8; 1];
    if tls.read_exact(&mut first).await.is_err() {
        return;
    }
    applications.fetch_add(1, Ordering::SeqCst);
    if first != [3] {
        return;
    }
    if let Ok(mut ffmpeg) = tokio::net::TcpStream::connect(backend).await
        && ffmpeg.write_all(&first).await.is_ok()
    {
        let _ = tokio::io::copy_bidirectional(&mut tls, &mut ffmpeg).await;
    }
}
