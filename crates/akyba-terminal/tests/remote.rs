//! A terminal whose program runs on another Mac: its screen comes in, its typing and size go out.

use akyba_terminal::remote::ToRemote;
use akyba_terminal::terminal::{GridSize, Terminal};

#[test]
fn draws_what_comes_in_and_sends_what_goes_out() {
    let (mut terminal, _output, ends) = Terminal::remote(GridSize { cols: 40, rows: 10 });
    assert!(terminal.is_remote());
    assert_eq!(terminal.foreground_pid(), None);

    terminal.advance(b"acme-api $ pnpm test");
    assert!(terminal.screen_text().iter().any(|line| line.contains("acme-api $ pnpm test")));

    terminal.write(b"y".to_vec());
    assert_eq!(ends.requests.try_recv(), Ok(ToRemote::Input(b"y".to_vec())));
    terminal.resize(GridSize { cols: 60, rows: 20 });
    assert_eq!(ends.requests.try_recv(), Ok(ToRemote::Resize(GridSize { cols: 60, rows: 20 })));
    assert_eq!(terminal.size(), GridSize { cols: 60, rows: 20 });

    drop(terminal);
    assert_eq!(ends.requests.try_recv(), Ok(ToRemote::Detach));
}
