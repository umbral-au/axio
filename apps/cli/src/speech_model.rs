//! Axio Desktop's download of the speech model for dictation. Desktop starts
//! it after the user asks for the model, checks every byte that arrives here
//! and keeps the file only if all of them match.
use std::io::{self, IsTerminal, Write};

use axio_runtime::{Cancel, Config, Request, Runtime};

/// The only address this can fetch. It names a commit, so the bytes behind it
/// don't change.
const ADDRESS: &str = "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf";
/// The host answers with the address of a server nearby.
const HOPS: usize = 5;

/// Writes the model to standard output, which has to be a pipe.
pub(crate) fn main() -> u8 {
    let mut out = io::stdout().lock();
    if out.is_terminal() {
        return 2;
    }
    let Ok(runtime) = Runtime::start(Config::default()) else {
        return 1;
    };
    match copy(&runtime, ADDRESS, &mut out) {
        Ok(()) => 0,
        Err(()) => 1,
    }
}

fn copy(runtime: &Runtime, address: &str, out: &mut impl Write) -> Result<(), ()> {
    let cancel = Cancel::new();
    let mut address = address.to_owned();
    for _ in 0..HOPS {
        let request = Request::new("GET", &address)
            .and_then(|r| r.header("user-agent", "axio"))
            .map_err(drop)?;
        let mut response = runtime.fetch(request, &cancel).map_err(drop)?;
        match response.status() {
            200 => {
                while let Some(piece) = response.chunk().map_err(drop)? {
                    // Desktop closes the pipe when the user stops the download.
                    out.write_all(&piece).map_err(drop)?;
                }
                return out.flush().map_err(drop);
            }
            301 | 302 | 303 | 307 | 308 => {
                address = next(&address, response.header("location").ok_or(())?).ok_or(())?;
            }
            _ => return Err(()),
        }
    }
    Err(())
}

/// Where a redirect leads. It never leaves an encrypted connection.
fn next(from: &str, to: &str) -> Option<String> {
    let (scheme, rest) = from.split_once("://")?;
    let to = if to.starts_with('/') && !to.starts_with("//") {
        let host = rest.split('/').next()?;
        format!("{scheme}://{host}{to}")
    } else {
        to.to_owned()
    };
    (scheme == "http" || to.starts_with("https://")).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    /// Answers one connection for each reply and returns the paths asked for.
    fn serve(replies: Vec<String>) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let served = thread::spawn(move || {
            let mut asked = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut head = Vec::new();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                for line in lines.by_ref().map_while(Result::ok) {
                    if line.is_empty() {
                        break;
                    }
                    head.push(line);
                }
                asked.push(head.join("\n"));
                let _ = stream.write_all(reply.as_bytes());
            }
            asked
        });
        (address, served)
    }

    fn runtime() -> Runtime {
        Runtime::start(Config::default()).unwrap()
    }

    fn redirect(to: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nlocation: {to}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        )
    }

    const TIDE: &str = "HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\ntide";

    #[test]
    fn desktop_download_keeps_the_published_model_revision() {
        assert_eq!(
            ADDRESS,
            "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf"
        );
    }

    #[test]
    fn the_model_arrives_through_a_redirect_without_naming_the_user() {
        let (address, served) = serve(vec![redirect("/near?part=1"), TIDE.into()]);
        let mut out = Vec::new();
        copy(&runtime(), &format!("{address}/model"), &mut out).unwrap();
        assert_eq!(out, b"tide");
        let asked = served.join().unwrap();
        assert!(asked[0].starts_with("GET /model HTTP/1.1"));
        assert!(asked[1].starts_with("GET /near?part=1 HTTP/1.1"));
        for head in asked {
            let mut names: Vec<_> = head
                .lines()
                .skip(1)
                .map(|line| line.split(':').next().unwrap().to_ascii_lowercase())
                .collect();
            names.sort();
            assert_eq!(names, ["host", "user-agent"], "{head}");
        }
    }

    #[test]
    fn an_error_page_or_an_endless_redirect_is_not_the_model() {
        let missing =
            "HTTP/1.1 404 Not Found\r\ncontent-length: 4\r\nconnection: close\r\n\r\ngone";
        let (address, served) = serve(vec![missing.into()]);
        let mut out = Vec::new();
        assert!(copy(&runtime(), &address, &mut out).is_err());
        served.join().unwrap();
        let (address, served) = serve(vec![redirect("/again"); HOPS]);
        assert!(copy(&runtime(), &address, &mut out).is_err());
        assert_eq!(served.join().unwrap().len(), HOPS);
        assert!(out.is_empty());
    }

    #[test]
    fn a_model_that_breaks_off_is_an_error() {
        let half = "HTTP/1.1 200 OK\r\ncontent-length: 9\r\nconnection: close\r\n\r\ntide";
        let (address, served) = serve(vec![half.into()]);
        assert!(copy(&runtime(), &address, &mut Vec::new()).is_err());
        served.join().unwrap();
    }

    #[test]
    fn a_redirect_never_leaves_an_encrypted_connection() {
        let from = "https://host.example/a/b";
        for (to, wanted) in [
            ("https://near.example/c?d", Some("https://near.example/c?d")),
            ("/c", Some("https://host.example/c")),
            ("http://near.example/c", None),
            ("//near.example/c", None),
            ("ftp://near.example/c", None),
            ("c", None),
        ] {
            assert_eq!(next(from, to).as_deref(), wanted, "{to}");
        }
        assert!(ADDRESS.starts_with("https://"));
    }
}
