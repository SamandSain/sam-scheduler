//! Live projects: listening to a project while it is open, and telling the others where this person
//! is. The server's answer stays open and grows by a line for each thing that happens.
use super::{Client, RequestError};
use reqwest::header::ACCEPT;
use sam_domain::live::{Event, Move};

/// The longest one answer is listened to. The app then asks again, so a connection that died without a word is not kept.
#[cfg(not(target_arch = "wasm32"))]
const LONGEST: std::time::Duration = std::time::Duration::from_secs(600);
/// A line longer than this is not one of ours (a hundred people with their places are far below it).
const MAX_LINE: usize = 1024 * 1024;

/// Cuts the stream into lines, wherever the network cut it into pieces.
#[derive(Default)]
struct Lines(Vec<u8>);

impl Lines {
    /// Passes on each whole line: an event, or None for a heartbeat. False when `hear` has had enough.
    fn feed(&mut self, bytes: &[u8], hear: &mut impl FnMut(Option<Event>) -> bool) -> bool {
        for byte in bytes {
            if *byte != b'\n' {
                self.0.push(*byte);
                if self.0.len() > MAX_LINE { return false; }
                continue;
            }
            let line = std::mem::take(&mut self.0);
            let go_on = match line.strip_prefix(b"data: ") {
                // A kind of event this app does not know yet is left out.
                Some(data) => serde_json::from_slice(data).map_or(true, |event| hear(Some(event))),
                None => !line.starts_with(b":") || hear(None),
            };
            if !go_on { return false; }
        }
        true
    }
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Listens until `hear` answers false or the connection ends (Ok), or it could not be opened (Err). `hear` also gets a
    /// None about every fifteen seconds in which nothing happened.
    pub async fn listen_live(&self, id: &str, mut hear: impl FnMut(Option<Event>) -> bool) -> Result<(), RequestError> {
        let request = self.http.get(self.project_url(id, Some("live"))?).header(ACCEPT, "text/event-stream");
        #[cfg(not(target_arch = "wasm32"))]
        let request = request.timeout(LONGEST);
        let response = self.send(request).await?;
        let status = response.status();
        if !status.is_success() {
            let refused = self.project_response::<serde_json::Value>(response).await.err();
            return Err(refused.unwrap_or_else(|| RequestError::new(Some(status.as_u16()), None, "The live connection was refused.")));
        }
        let mut lines = Lines::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Read;
            let (mut response, mut piece) = (response, [0u8; 8192]);
            // An error in the middle is an ended connection like any other: the app asks again.
            while let Ok(n @ 1..) = response.read(&mut piece) {
                if !lines.feed(&piece[..n], &mut hear) { break; }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            use futures_util::StreamExt;
            let mut pieces = std::pin::pin!(response.bytes_stream());
            while let Some(Ok(piece)) = pieces.next().await {
                if !lines.feed(&piece, &mut hear) { break; }
            }
        }
        Ok(())
    }

    /// Tells the others where this person is now.
    pub async fn move_live(&self, id: &str, to: &Move) -> Result<(), RequestError> {
        let response = self.send(self.http.post(self.project_url(id, Some("live"))?).json(to)).await?;
        if response.status().is_success() { return Ok(()); }
        let status = response.status();
        let refused = self.project_response::<serde_json::Value>(response).await.err();
        Err(refused.unwrap_or_else(|| RequestError::new(Some(status.as_u16()), None, "The live connection was refused.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::live::Place;

    #[test]
    fn lines_arrive_whole_however_the_network_cuts_them() {
        let event = Event::Moved { id: 7, place: Place { activity: Some("Ärger 1".into()), ..Default::default() } };
        let stream = format!(":\n\ndata: {}\n\ndata: {{\"applause\":{{}}}}\n\ndata: {}\n\n", serde_json::to_string(&event).unwrap(), serde_json::to_string(&event).unwrap());
        for size in [1, 3, 7, stream.len()] {
            let (mut lines, mut heard) = (Lines::default(), Vec::new());
            for piece in stream.as_bytes().chunks(size) { assert!(lines.feed(piece, &mut |event| { heard.push(event); true })); }
            assert_eq!(heard, [None, Some(event.clone()), Some(event.clone())], "in pieces of {size}");
        }
        let mut count = 0;
        assert!(!Lines::default().feed(stream.as_bytes(), &mut |_| { count += 1; count < 2 }), "it stops when told to");
        assert_eq!(count, 2);
    }
}
