use super::*;
use std::{
    net::Shutdown,
    process::{Command, Stdio},
};

#[test]
fn consumes_only_the_exact_ticket() {
    for op in [1, 4] {
        for case in 0..5 {
            let mut ticket = Ticket::new(op).expect("ticket");
            let (mut server, mut client) = UnixStream::pair().expect("pair");
            let mut data = vec![op];
            data.extend(ticket.token);
            match case {
                1 => data[0] = 5 - op,
                2 => data[1] ^= 1,
                3 => data.push(0),
                4 => ticket.issued -= Duration::from_secs(61),
                _ => {}
            }
            client.write_all(&data).expect("request");
            client.shutdown(Shutdown::Write).expect("eof");
            assert_eq!(ticket.accept(&mut server, op).is_ok(), case == 0);
        }
    }
}

#[test]
fn spent_member_reference_cannot_open_next_request() {
    let first = Ticket::new(4).expect("first");
    let mut frame = vec![4];
    frame.extend(first.token);
    for (ticket, expected) in [(first, true), (Ticket::new(4).expect("next"), false)] {
        let (mut server, mut client) = UnixStream::pair().expect("pair");
        client.write_all(&frame).expect("frame");
        client.shutdown(Shutdown::Write).expect("eof");
        assert_eq!(ticket.accept(&mut server, 4).is_ok(), expected);
    }
}

#[test]
fn exact_private_amounts() {
    let value = projection(Record::Balances {
        savings: u128::MAX,
        shares: 0,
    });
    assert_eq!(
        value,
        json!({"kind":"balances","savings":u128::MAX.to_string(),"shares":"0"})
    );
}

#[test]
#[ignore = "run with modules/sacco_core/privacy/test_bridge.sh"]
fn cpp_wallet_connection() {
    let dir = std::path::PathBuf::from(std::env::var_os("SACCO_BRIDGE_TEST_DIR").expect("scratch"));
    let app = dir.join("app");
    let dir = dir.join("session");
    let listener = listen(&dir).expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    for operation in [1, 2, 3, 1, 4].into_iter().enumerate() {
        let (i, op) = operation;
        let ticket = Ticket::new(op).expect("ticket");
        let mut child = Command::new(&app)
            .env("SACCO_PRIVATE_SOCKET", dir.join("wallet.sock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("app");
        writeln!(
            child.stdin.take().expect("app input"),
            "{op} {}",
            ticket.reference()
        )
        .expect("send");
        let until = std::time::Instant::now() + Duration::from_secs(5);
        let mut conn = loop {
            match listener.accept() {
                Ok((c, _)) => break c,
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => panic!("app did not connect"),
            }
        };
        ticket.accept(&mut conn, op).expect("app request");
        let reply = match i {
            0 | 4 => projection(Record::Repayment { amount: 50_000 }),
            3 => json!({"kind":"repayment","amount":"50000","reference":"private"}),
            _ => json!({"status":"pending","transaction":"synthetic"}),
        };
        conn.write_all(reply.to_string().as_bytes())
            .expect("response");
        drop(conn);
        let out = child.wait_with_output().expect("app exit");
        assert!(out.status.success());
        let shown: Value = serde_json::from_slice(&out.stdout).expect("app response");
        if i == 3 {
            assert_eq!(
                shown,
                json!({"status":"error","error":"Record unavailable"})
            );
        } else {
            assert_eq!(shown, reply);
        }
    }
}
