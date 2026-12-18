//! The server driven as a phone would, over real sockets on this Mac's loopback.

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use akyba_phone::{Event, Server};
use tungstenite::Message;

const PAGE: &str = "<!doctype html><title>Akyba</title>";

fn start() -> (Server, async_channel::Receiver<Event>) {
    Server::start(SocketAddr::from(([127, 0, 0, 1], 0)), PAGE).expect("the server starts")
}

fn next(events: &async_channel::Receiver<Event>) -> Event {
    for _ in 0..200 {
        if let Ok(event) = events.try_recv() {
            return event;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no event within two seconds");
}

fn get(server: &Server, path: &str) -> String {
    let mut stream = TcpStream::connect(server.address()).expect("connects");
    write!(stream, "GET {path} HTTP/1.1\r\nHost: phone\r\n\r\n").expect("sends");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("reads");
    response
}

fn phone(server: &Server) -> tungstenite::WebSocket<TcpStream> {
    let stream = TcpStream::connect(server.address()).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(2))).expect("sets a timeout");
    let url = format!("ws://{}/socket", server.address());
    tungstenite::client(url, stream).expect("the WebSocket opens").0
}

#[test]
fn serves_the_page_and_nothing_else() {
    let (server, _events) = start();
    let page = get(&server, "/");
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(page.ends_with(PAGE), "{page}");
    assert!(get(&server, "/secrets").starts_with("HTTP/1.1 404"));
    assert!(get(&server, "/socket").starts_with("HTTP/1.1 404"), "a socket only with an upgrade");
}

#[test]
fn carries_messages_both_ways() {
    let (server, events) = start();
    let mut phone = phone(&server);
    let Event::Connected(client) = next(&events) else { panic!("connected first") };

    phone.send(Message::text("hello")).expect("sends text");
    assert_eq!(next(&events), Event::Text(client, "hello".into()));
    phone.send(Message::binary(vec![1, 2, 3])).expect("sends bytes");
    assert_eq!(next(&events), Event::Binary(client, vec![1, 2, 3]));

    assert!(server.send_text(client, "from the mac"));
    assert_eq!(phone.read().expect("reads"), Message::text("from the mac"));
    assert!(server.send_binary(client, b"\x1b[1mbold".to_vec()));
    assert_eq!(phone.read().expect("reads"), Message::binary(b"\x1b[1mbold".to_vec()));

    phone.close(None).expect("closes");
    assert_eq!(next(&events), Event::Closed(client));
    assert!(!server.send_text(client, "gone"));
}

#[test]
fn each_phone_is_its_own_client() {
    let (server, events) = start();
    let mut first = phone(&server);
    let Event::Connected(one) = next(&events) else { panic!() };
    let mut second = phone(&server);
    let Event::Connected(two) = next(&events) else { panic!() };
    assert_ne!(one, two);
    assert!(server.send_text(two, "for two"));
    assert_eq!(second.read().expect("reads"), Message::text("for two"));
    first.send(Message::text("from one")).expect("sends");
    assert_eq!(next(&events), Event::Text(one, "from one".into()));
}

#[test]
fn disconnecting_a_phone_closes_its_socket() {
    let (server, events) = start();
    let mut phone = phone(&server);
    let Event::Connected(client) = next(&events) else { panic!() };
    server.disconnect(client);
    loop {
        match phone.read() {
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    assert_eq!(next(&events), Event::Closed(client));
}

#[test]
fn a_phone_too_far_behind_is_let_go() {
    let (server, events) = start();
    // Connected, but never reading: its queue and the socket's buffers fill.
    let _phone = phone(&server);
    let Event::Connected(client) = next(&events) else { panic!() };
    let chunk = vec![b'x'; 64 * 1024];
    let kept = (0..10_000).take_while(|_| server.send_binary(client, chunk.clone())).count();
    assert!(kept < 10_000, "the phone was never let go");
    assert!(!server.send_text(client, "after"));
}

#[test]
fn stopping_the_server_lets_phones_go() {
    let (server, events) = start();
    let mut phone = phone(&server);
    let Event::Connected(_) = next(&events) else { panic!() };
    drop(server);
    loop {
        match phone.read() {
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

#[test]
fn answers_a_phones_ping() {
    let (server, events) = start();
    let mut phone = phone(&server);
    let Event::Connected(_) = next(&events) else { panic!("connected first") };
    phone.send(Message::Ping(b"heartbeat".to_vec().into())).expect("pings");
    loop {
        match phone.read().expect("an answer within two seconds") {
            Message::Pong(data) => {
                assert_eq!(data.as_ref(), b"heartbeat");
                break;
            }
            Message::Ping(_) => {}
            other => panic!("expected a pong, got {other:?}"),
        }
    }
}
