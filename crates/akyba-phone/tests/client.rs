//! A linked Mac's side of the WebSocket, against the real server on loopback.

use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use akyba_phone::client::{Incoming, Link, is_akyba};
use akyba_phone::{Event, Server};

fn next<T>(receiver: &async_channel::Receiver<T>) -> T {
    for _ in 0..200 {
        if let Ok(item) = receiver.try_recv() {
            return item;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing arrived in two seconds")
}

#[test]
fn links_both_ways_and_hears_the_end() {
    let (server, events) = Server::start(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 0)), "page").expect("listens");
    let stream = TcpStream::connect(server.address()).expect("connects");
    let (link, incoming) = Link::open(stream, "studio").expect("opens the link");

    let Event::Connected(client) = next(&events) else { panic!("connected first") };
    assert!(link.send_text(r#"{"type":"hello","token":"ab"}"#));
    assert_eq!(next(&events), Event::Text(client, r#"{"type":"hello","token":"ab"}"#.into()));
    assert!(link.send_binary(vec![1, b'p', 7]));
    assert_eq!(next(&events), Event::Binary(client, vec![1, b'p', 7]));

    assert!(server.send_text(client, r#"{"type":"welcome","mac":"Studio"}"#));
    assert_eq!(next(&incoming), Incoming::Text(r#"{"type":"welcome","mac":"Studio"}"#.into()));
    assert!(server.send_binary(client, vec![9, 9]));
    assert_eq!(next(&incoming), Incoming::Binary(vec![9, 9]));

    server.disconnect(client);
    assert_eq!(next(&incoming), Incoming::Closed);
    drop(link);
}

#[test]
fn dropping_the_link_ends_it_on_the_server() {
    let (server, events) = Server::start(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 0)), "page").expect("listens");
    let stream = TcpStream::connect(server.address()).expect("connects");
    let (link, _incoming) = Link::open(stream, "studio").expect("opens the link");
    let Event::Connected(client) = next(&events) else { panic!("connected first") };
    drop(link);
    assert_eq!(next(&events), Event::Closed(client));
}

#[test]
fn knows_akyba_by_its_greeting() {
    let asks = |page: &'static str| {
        let (server, events) = Server::start(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 0)), page).expect("listens");
        let stream = TcpStream::connect(server.address()).expect("connects");
        let is = is_akyba(stream, "studio");
        assert!(events.try_recv().is_err(), "asking isn't connecting: the app hears nothing of it");
        is
    };
    assert!(asks("Akyba listens here for Akyba on your iPhone."));
    assert!(!asks("Something else"));
    assert!(!asks(""));
}

#[test]
fn a_server_that_isnt_akyba_is_refused() {
    let listener = std::net::TcpListener::bind("[::1]:0").expect("listens");
    let address = listener.local_addr().expect("an address");
    std::thread::spawn(move || {
        use std::io::{Read as _, Write as _};
        let (mut stream, _) = listener.accept().expect("accepts");
        let mut buffer = [0; 1024];
        let _ = stream.read(&mut buffer);
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    });
    let stream = TcpStream::connect(address).expect("connects");
    assert!(Link::open(stream, "studio").is_err());
}

#[test]
fn answers_the_other_macs_ping() {
    let listener = std::net::TcpListener::bind("[::1]:0").expect("listens");
    let address = listener.local_addr().expect("an address");
    let other = std::thread::spawn(move || {
        use tungstenite::Message;
        let (stream, _) = listener.accept().expect("accepts");
        stream.set_read_timeout(Some(Duration::from_secs(2))).expect("sets a timeout");
        let mut socket = tungstenite::accept(stream).expect("the WebSocket opens");
        socket.send(Message::Ping(b"heartbeat".to_vec().into())).expect("pings");
        loop {
            match socket.read().expect("an answer within two seconds") {
                Message::Pong(data) => return data.to_vec(),
                Message::Ping(_) => {}
                other => panic!("expected a pong, got {other:?}"),
            }
        }
    });
    let stream = TcpStream::connect(address).expect("connects");
    let (_link, _incoming) = Link::open(stream, "studio").expect("opens the link");
    assert_eq!(other.join().expect("the other Mac ran"), b"heartbeat");
}
