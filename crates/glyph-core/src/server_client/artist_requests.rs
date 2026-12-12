//! Portraits and badges use the same public metadata. Collect a short burst
//! per server client, including listeners joining an already running request.
use super::{ArtistMetaItem, ArtistsMetaResponse, ServerClient, ServerError};
use anyhow::{anyhow, Result};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

// The Worker resolves up to ten cold entries per call, even on a larger batch.
const BATCH: usize = 10;
type Reply = oneshot::Sender<Result<Option<ArtistMetaItem>>>;

#[derive(Default)]
pub(super) struct Queue {
    pending: VecDeque<String>,
    listeners: HashMap<String, Vec<Reply>>,
    paused: Option<(Instant, ServerError)>,
}

impl ServerClient {
    pub async fn artists_meta(&self, names: &[String]) -> Result<ArtistsMetaResponse> {
        let mut replies = Vec::new();
        {
            let mut queue = self
                .artist_requests
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((until, err)) = &queue.paused {
                if *until > Instant::now() {
                    return Err(err.clone().into());
                }
                queue.paused = None;
            }
            let start = queue.listeners.is_empty();
            let mut seen = std::collections::HashSet::new();
            for name in names {
                let name = name.trim();
                let key = name.to_lowercase();
                if name.is_empty() || name.len() > 160 || !seen.insert(key.clone()) {
                    continue;
                }
                let (tx, rx) = oneshot::channel();
                if !queue.listeners.contains_key(&key) {
                    queue.pending.push_back(name.to_owned());
                }
                queue.listeners.entry(key).or_default().push(tx);
                replies.push(rx);
            }
            if start && !replies.is_empty() {
                let client = self.clone();
                tokio::spawn(async move { client.drain_artist_requests().await });
            }
        }
        let mut items = Vec::new();
        for reply in replies {
            if let Some(item) = reply.await?? {
                items.push(item);
            }
        }
        Ok(ArtistsMetaResponse { items })
    }

    async fn drain_artist_requests(&self) {
        tokio::time::sleep(Duration::from_millis(45)).await;
        loop {
            let names = {
                let mut queue = self
                    .artist_requests
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let mut names = Vec::new();
                while names.len() < BATCH {
                    let Some(name) = queue.pending.pop_front() else {
                        break;
                    };
                    let key = name.to_lowercase();
                    if queue.listeners[&key].iter().all(oneshot::Sender::is_closed) {
                        queue.listeners.remove(&key);
                    } else {
                        names.push(name);
                    }
                }
                if names.is_empty() {
                    return;
                }
                names
            };
            let result = self.fetch_artists_meta(&names).await;
            let mut queue = self
                .artist_requests
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(response) => {
                    // The server can reorder entries and omit unknown names.
                    for name in names {
                        let key = name.to_lowercase();
                        let item = response
                            .items
                            .iter()
                            .find(|i| i.name.trim().to_lowercase() == key);
                        for tx in queue.listeners.remove(&key).unwrap_or_default() {
                            let _ = tx.send(Ok(item.cloned()));
                        }
                    }
                }
                Err(error) => {
                    let server = error.downcast_ref::<ServerError>();
                    if let Some(err) =
                        server.filter(|e| e.status == 429 || e.status == 503 || e.code == "banned")
                    {
                        let blocked = matches!(err.code.as_str(), "temporarily_blocked" | "banned");
                        let secs = err.retry_after_s.unwrap_or(if blocked { 900 } else { 5 });
                        queue.paused = Some((
                            Instant::now() + Duration::from_secs(secs.clamp(1, 86_400)),
                            err.clone(),
                        ));
                    }
                    // A failed connection must not turn a whole scroll into retries.
                    queue.pending.clear();
                    for tx in queue.listeners.drain().flat_map(|(_, list)| list) {
                        let err = server
                            .cloned()
                            .map(anyhow::Error::from)
                            .unwrap_or_else(|| anyhow!("{error}"));
                        let _ = tx.send(Err(err));
                    }
                }
            }
            if queue.pending.is_empty() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[tokio::test]
    async fn concurrent_names_share_batches_and_back_off_together() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for size in [10, 2, 1] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = vec![];
                let names = loop {
                    let mut buf = [0; 2048];
                    let n = socket.read(&mut buf).unwrap();
                    assert_ne!(n, 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        if let Ok(req) = serde_json::from_slice::<glyph_protocol::ArtistsMetaRequest>(
                            &bytes[end + 4..],
                        ) {
                            break req.names;
                        }
                    }
                };
                assert_eq!(names.len(), size);
                let (status, body) = if size == 1 {
                    (
                        429,
                        serde_json::json!({"code":"rate_limited","message":"wait"}),
                    )
                } else {
                    let items: Vec<_> = names
                        .into_iter()
                        .rev()
                        .map(|name| serde_json::json!({"name":name,"verified":true}))
                        .collect();
                    (200, serde_json::json!({"items":items}))
                };
                let body = body.to_string();
                write!(socket, "HTTP/1.1 {status} Test\r\nRetry-After: 30\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let client = ServerClient::new(&base, reqwest::Client::new(), "metadata-test".into());
        let names: Vec<_> = (0..12).map(|i| format!("Artist {i}")).collect();
        let photos = futures::future::join_all(
            names
                .iter()
                .map(|n| client.artists_meta(std::slice::from_ref(n))),
        );
        let (photos, badges) = tokio::join!(photos, client.artists_meta(&names));
        let badges = badges.unwrap().items;
        assert_eq!(badges.len(), names.len());
        for (i, photo) in photos.into_iter().enumerate() {
            assert_eq!(photo.unwrap().items[0], badges[i]);
            assert_eq!(badges[i].name, names[i]);
        }
        for name in ["Busy", "Queued"] {
            let error = client.artists_meta(&[name.into()]).await.unwrap_err();
            let err = error.downcast_ref::<ServerError>().unwrap();
            assert_eq!((err.status, err.retry_after_s), (429, Some(30)));
        }
        server.join().unwrap();
    }
}
