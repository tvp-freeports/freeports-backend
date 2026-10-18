//! The runtime: worker threads from the setting, and a shutdown that lets open requests finish.

use std::num::NonZeroUsize;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use freeports_backend::config::Threads;
use freeports_backend::{runtime, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

mod threads {
    use super::*;

    #[test]
    fn as_many_workers_as_the_setting() {
        let threads = Threads::Fixed(NonZeroUsize::new(3).unwrap());
        let runtime = runtime(threads).unwrap();
        assert_eq!(runtime.metrics().num_workers(), 3);
    }

    #[test]
    fn auto_is_one_per_cpu() {
        let runtime = runtime(Threads::Auto).unwrap();
        assert_eq!(runtime.metrics().num_workers(), Threads::Auto.count());
    }

    #[test]
    fn the_runtime_has_timers_and_io() {
        let threads = Threads::Fixed(NonZeroUsize::new(1).unwrap());
        runtime(threads).unwrap().block_on(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            TcpListener::bind("127.0.0.1:0").await.unwrap();
        });
    }
}

mod shutdown {
    use super::*;

    const SLOW: Duration = Duration::from_millis(300);

    fn slow_router() -> Router {
        Router::new().route(
            "/slow",
            get(|| async {
                tokio::time::sleep(SLOW).await;
                "done"
            }),
        )
    }

    async fn get_slow(address: std::net::SocketAddr) -> String {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream
            .write_all(b"GET /slow HTTP/1.1\r\nHost: node\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }

    #[tokio::test]
    async fn serving_ends_when_the_signal_comes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(serve(listener, slow_router(), async {
            stopped.await.ok();
        }));
        stop.send(()).unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(2), server).await;
        assert!(ended.expect("serving did not end").unwrap().is_ok());
    }

    #[tokio::test]
    async fn an_open_request_is_answered_before_serving_ends() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(serve(listener, slow_router(), async {
            stopped.await.ok();
        }));
        let request = tokio::spawn(get_slow(address));
        tokio::time::sleep(SLOW / 3).await;
        stop.send(()).unwrap();
        let answer = request.await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.ends_with("done"), "{answer}");
        let ended = tokio::time::timeout(Duration::from_secs(2), server).await;
        assert!(ended.expect("serving did not end").unwrap().is_ok());
    }

    #[tokio::test]
    async fn no_new_connection_is_accepted_after_the_signal() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(serve(listener, slow_router(), async {
            stopped.await.ok();
        }));
        stop.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .expect("serving did not end")
            .unwrap()
            .unwrap();
        assert!(TcpStream::connect(address).await.is_err());
    }
}
