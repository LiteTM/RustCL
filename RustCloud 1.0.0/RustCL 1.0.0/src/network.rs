//! TCP server the CloudBridge plugins connect to.
use crate::cloud::{lock, Shared};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub async fn listen(shared: Shared, addr: String, limit: usize) -> anyhow::Result<()> {
    let listener = TcpListener::bind(&addr).await?;
    tokio::spawn(async move {
        loop {
            if let Ok((sock, peer)) = listener.accept().await {
                tokio::spawn(client(shared.clone(), sock, peer.to_string(), limit));
            }
        }
    });
    Ok(())
}

async fn client(shared: Shared, sock: TcpStream, peer: String, limit: usize) {
    let _ = sock.set_nodelay(true);
    let (mut rd, mut wr) = sock.into_split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let id = lock(&shared).add_conn(tx, peer);
    tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if wr.write_all(&bytes).await.is_err() { break; }
        }
    });
    let mut len = [0u8; 4];
    loop {
        if rd.read_exact(&mut len).await.is_err() { break; }
        let n = u32::from_be_bytes(len) as usize;
        if n > limit { break; }
        let mut body = vec![0; n];
        if rd.read_exact(&mut body).await.is_err() { break; }
        lock(&shared).on_packet(id, &body);
    }
    lock(&shared).drop_conn(id);
}
