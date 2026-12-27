//! Sends a homebrew program to a console whose hbmenu waits in NetLoader, as nxlink does. Only
//! ever with a program to send: an empty connection can be taken for one.
use anyhow::{bail, ensure, Context, Result};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PORT: u16 = 28280;
/// NetLoader reads each piece into a buffer of 16 KiB.
const PIECE: usize = 16 * 1024 - 64;

/// A zlib stream in pieces, stored as it is (no compression: the programs are small).
fn pieces(data: &[u8]) -> Vec<Vec<u8>> {
    let (mut a, mut b) = (1u32, 0u32);
    for x in data { a = (a + u32::from(*x)) % 65521; b = (b + a) % 65521; }
    let n = data.chunks(PIECE).count();
    let mut out: Vec<Vec<u8>> = data.chunks(PIECE).enumerate().map(|(i, c)| {
        let len = c.len() as u16;
        let mut v = if i == 0 { vec![0x78, 0x01] } else { vec![] };
        v.push(u8::from(i + 1 == n));
        v.extend(len.to_le_bytes());
        v.extend((!len).to_le_bytes());
        v.extend(c);
        v
    }).collect();
    if let Some(last) = out.last_mut() { last.extend(((b << 16) | a).to_be_bytes()); }
    out
}

/// `args`: its words after its own name.
pub async fn send(host: &str, name: &str, data: &[u8], args: &[&str]) -> Result<()> {
    send_to(host, PORT, name, data, args).await
}

async fn send_to(host: &str, port: u16, name: &str, data: &[u8], args: &[&str]) -> Result<()> {
    ensure!(!data.is_empty() && data.len() < 64 << 20, "nothing to send");
    let slow = Duration::from_secs(10);
    let mut s = match tokio::time::timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((host, port))).await {
        Ok(Ok(s)) => s,
        _ => bail!("{host} doesn't answer. On the console, open hbmenu and press Y, so that it shows NetLoader."),
    };
    let reply = |code: i32| match code {
        0 => Ok(()),
        -1 => bail!("the console couldn't create the file"),
        -2 => bail!("the console's SD card is full"),
        -3 => bail!("the console has too little memory free"),
        c => bail!("the console refused it ({c})"),
    };
    tokio::time::timeout(slow, async {
        s.write_all(&(name.len() as u32).to_le_bytes()).await?;
        s.write_all(name.as_bytes()).await?;
        s.write_all(&(data.len() as u32).to_le_bytes()).await?;
        reply(s.read_i32_le().await?)
    }).await.context("the console stopped answering")??;
    tokio::time::timeout(Duration::from_secs(60), async {
        for p in pieces(data) {
            s.write_all(&(p.len() as u32).to_le_bytes()).await?;
            s.write_all(&p).await?;
        }
        reply(s.read_i32_le().await?)
    }).await.context("the console stopped answering")??;
    let words: Vec<u8> = args.iter().flat_map(|a| a.bytes().chain([0])).collect();
    s.write_all(&(words.len() as u32).to_le_bytes()).await?;
    s.write_all(&words).await?;
    s.shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A NetLoader: what the real nxlink was seen to send is what it takes.
    async fn loader(l: tokio::net::TcpListener, answer: i32) -> (String, Vec<u8>, Vec<u8>) {
        let (mut s, _) = l.accept().await.unwrap();
        let mut name = vec![0; s.read_u32_le().await.unwrap() as usize];
        s.read_exact(&mut name).await.unwrap();
        let size = s.read_u32_le().await.unwrap() as usize;
        s.write_all(&answer.to_le_bytes()).await.unwrap();
        if answer != 0 { return (String::new(), vec![], vec![]); }
        let (mut z, mut sum) = (vec![], 0);
        while sum < size {
            let n = s.read_u32_le().await.unwrap() as usize;
            assert!(n <= 16384, "more than NetLoader's buffer");
            let mut p = vec![0; n];
            s.read_exact(&mut p).await.unwrap();
            let head = if z.is_empty() { 7 } else { 5 };
            sum += u16::from_le_bytes([p[head - 4], p[head - 3]]) as usize;
            z.push(p);
        }
        s.write_all(&0i32.to_le_bytes()).await.unwrap();
        let mut words = vec![0; s.read_u32_le().await.unwrap() as usize];
        s.read_exact(&mut words).await.unwrap();
        (String::from_utf8(name).unwrap(), z.concat(), words)
    }

    #[tokio::test]
    async fn a_program_arrives_whole_with_its_words() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let data: Vec<u8> = (0..70_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
        let there = tokio::spawn(loader(l, 0));
        send_to("127.0.0.1", port, "a.nro", &data, &["key", "two"]).await.unwrap();
        let (name, z, words) = there.await.unwrap();
        assert_eq!((name.as_str(), words.as_slice()), ("a.nro", b"key\0two\0".as_slice()));
        assert_eq!(unpack(&z), data);
    }

    /// Stored blocks only, and the check sum at the end.
    fn unpack(z: &[u8]) -> Vec<u8> {
        assert_eq!((u32::from(z[0]) * 256 + u32::from(z[1])) % 31, 0);
        let (mut at, mut out) = (2, vec![]);
        loop {
            let (last, len) = (z[at], u16::from_le_bytes([z[at + 1], z[at + 2]]));
            assert_eq!(!len, u16::from_le_bytes([z[at + 3], z[at + 4]]));
            out.extend(&z[at + 5..at + 5 + len as usize]);
            at += 5 + len as usize;
            if last == 1 { break; }
        }
        let (mut a, mut b) = (1u64, 0u64);
        for x in &out { a = (a + u64::from(*x)) % 65521; b = (b + a) % 65521; }
        assert_eq!(z[at..], (((b << 16) | a) as u32).to_be_bytes());
        out
    }

    #[tokio::test]
    async fn a_refusal_and_nobody_there_are_said_plainly() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(loader(l, -2));
        assert!(send_to("127.0.0.1", port, "a.nro", b"x", &[]).await.unwrap_err().to_string().contains("SD card is full"));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        assert!(send_to("127.0.0.1", port, "a.nro", b"x", &[]).await.unwrap_err().to_string().contains("press Y"));
    }
}
