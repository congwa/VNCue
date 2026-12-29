use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{BufReader, DuplexStream, duplex};

struct Dirs(PathBuf);

impl Dirs {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("vt-parcel-{}", crate::pairing::random_id()));
        fs::create_dir_all(dir.join("from")).unwrap();
        fs::create_dir_all(dir.join("to")).unwrap();
        Self(dir)
    }

    fn from(&self, name: &str) -> PathBuf {
        self.0.join("from").join(name)
    }

    fn to(&self, name: &str) -> PathBuf {
        self.0.join("to").join(name)
    }

    fn file(&self, name: &str, size: usize) -> PathBuf {
        let at = self.from(name);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, content(size)).unwrap();
        at
    }

    fn inbox(&self) -> Inbox {
        Inbox::new(self.0.join("to"))
    }

    /// 收件文件夹里的全部名称，包括隐藏的。
    fn landed(&self) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(self.0.join("to")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = fs::set_permissions(self.0.join("to"), fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 由位置决定的内容，错位也能看出来。
fn content(size: usize) -> Vec<u8> {
    (0..size as u64).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

fn load(roots: &[PathBuf]) -> Load {
    Load::scan(crate::pairing::random_id(), roots).unwrap()
}

type Got = (Result<(), Stop>, Option<Received>);

async fn deliver(inbox: &Inbox, load: &mut Load, cancel: &CancellationToken) -> Got {
    let (a, b) = duplex(64 * 1024);
    tokio::join!(send(BufReader::new(a), load, cancel, |_| ()), inbox.receive("p", BufReader::new(b)))
}

/// 中间的线路：发出 `limit` 字节后断开。`deaf` 表示把对方的最后回复弄丢。返回实际发出的字节数。
async fn through(inbox: &Inbox, load: &mut Load, limit: u64, deaf: bool) -> (Got, u64) {
    let (a, near) = duplex(64 * 1024);
    let (far, b) = duplex(64 * 1024);
    let sent = Arc::new(AtomicU64::new(0));
    let count = sent.clone();
    let line = async move {
        let ((mut near_r, mut near_w), (mut far_r, mut far_w)) = (tokio::io::split(near), tokio::io::split(far));
        let out = async {
            let mut block = vec![0; 16 * 1024];
            while count.load(Ordering::Relaxed) < limit {
                let n = near_r.read(&mut block).await.unwrap_or(0);
                if n == 0 || far_w.write_all(&block[..n]).await.is_err() {
                    break;
                }
                count.fetch_add(n as u64, Ordering::Relaxed);
            }
            if count.load(Ordering::Relaxed) < limit {
                std::future::pending::<()>().await;
            }
        };
        let back = async {
            // 第一行是“从哪里开始”，之后的按需丢掉。
            let mut byte = [0];
            while far_r.read(&mut byte).await.unwrap_or(0) == 1 {
                near_w.write_all(&byte).await.unwrap();
                if byte[0] == b'\n' && deaf {
                    break;
                }
            }
            while far_r.read(&mut byte).await.unwrap_or(0) == 1 {}
        };
        tokio::select! { () = out => {}, () = back => {} }
    };
    let cancel = CancellationToken::new();
    let (got, received, ()) = tokio::join!(send(BufReader::new(a), load, &cancel, |_| ()), inbox.receive("p", BufReader::new(b)), line);
    ((got, received), sent.load(Ordering::Relaxed))
}

#[tokio::test]
async fn folders_arrive_as_they_were() {
    let d = Dirs::new();
    d.file("照片/一月/a.jpg", 700_001);
    d.file("照片/空.txt", 0);
    let tool = d.file("照片/run.sh", 10);
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o4755)).unwrap();
    fs::set_permissions(d.file("照片/只读", 9), fs::Permissions::from_mode(0o444)).unwrap();
    fs::File::open(&tool).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
    fs::create_dir(d.from("照片/空文件夹")).unwrap();
    std::os::unix::fs::symlink("一月/a.jpg", d.from("照片/最新")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(d.from("s")).unwrap();
    fs::rename(d.from("s"), d.from("照片/s")).unwrap();
    let single = d.file("b.bin", MAX_BLOCK * 2);

    let mut load = load(&[d.from("照片"), single]);
    let (sent, got) = deliver(&d.inbox(), &mut load, &CancellationToken::new()).await;
    assert_eq!((sent, got.unwrap().names), (Ok(()), vec!["照片".to_owned(), "b.bin".to_owned()]));
    assert_eq!(d.landed(), ["b.bin", "照片"], "不留临时文件夹");
    assert!(fs::read(d.to("照片/一月/a.jpg")).unwrap() == content(700_001) && fs::read(d.to("b.bin")).unwrap() == content(MAX_BLOCK * 2));
    assert!(fs::read(d.to("照片/空.txt")).unwrap().is_empty() && d.to("照片/空文件夹").is_dir() && !d.to("照片/s").exists());
    assert_eq!(fs::read_link(d.to("照片/最新")).unwrap(), Path::new("一月/a.jpg"));
    let meta = fs::metadata(d.to("照片/run.sh")).unwrap();
    assert_eq!((meta.mode() & 0o7777, meta.mtime()), (0o755, 1_000_000_000));
    assert_eq!(fs::metadata(d.to("照片/只读")).unwrap().mode() & 0o777, 0o444);
    for name in ["b.bin", "照片", "照片/run.sh"] {
        let at = c_path(&d.to(name)).unwrap();
        let size = unsafe { libc::getxattr(at.as_ptr(), c"com.apple.quarantine".as_ptr(), std::ptr::null_mut(), 0, 0, 0) };
        assert!(size > 0, "{name} 没有标明来自别处");
    }
}

#[tokio::test]
async fn nothing_is_overwritten() {
    let d = Dirs::new();
    fs::write(d.to("a.txt"), "mine").unwrap();
    let (one, two) = (d.file("a.txt", 5), d.file("x/a.txt", 6));
    let inbox = d.inbox();
    let (_, got) = deliver(&inbox, &mut load(&[one, two]), &CancellationToken::new()).await;
    assert_eq!(got.unwrap().names, ["a 2.txt", "a 2 2.txt"]);
    assert_eq!(fs::read_to_string(d.to("a.txt")).unwrap(), "mine");
}

#[tokio::test]
async fn a_broken_line_resumes_where_it_stopped() {
    let d = Dirs::new();
    let size = MAX_BLOCK * 20;
    let mut load = load(&[d.file("a", size), d.file("b", size)]);
    let inbox = d.inbox();
    let cut = size as u64 * 3 / 2;
    let ((sent, got), _) = through(&inbox, &mut load, cut, false).await;
    assert!(sent == Err(Stop::Lost) && got.is_none());
    assert!(d.landed().iter().all(|n| n.starts_with(PREFIX)), "没收完的不露出来");
    let ((sent, got), again) = through(&inbox, &mut load, u64::MAX, false).await;
    assert!(sent == Ok(()) && got.is_some());
    assert!(again < size as u64 * 2 - cut + MAX_BLOCK as u64 * 2, "重发了 {again}");
    assert!(fs::read(d.to("a")).unwrap() == content(size) && fs::read(d.to("b")).unwrap() == content(size));
    assert_eq!(d.landed(), ["a", "b"]);
}

#[tokio::test]
async fn a_lost_answer_does_not_make_a_second_copy() {
    let d = Dirs::new();
    let mut load = load(&[d.file("a", 100)]);
    let inbox = d.inbox();
    let ((sent, got), _) = through(&inbox, &mut load, u64::MAX, true).await;
    assert!(sent == Err(Stop::Lost) && got.is_some());
    let (sent, got) = deliver(&inbox, &mut load, &CancellationToken::new()).await;
    assert!(sent == Ok(()) && got.is_none());
    assert_eq!(d.landed(), ["a"]);
}

#[tokio::test]
async fn cancelling_leaves_nothing_behind() {
    let d = Dirs::new();
    let mut load = load(&[d.file("a", MAX_BLOCK * 40)]);
    let inbox = d.inbox();
    let cancel = CancellationToken::new();
    let (a, b) = duplex(64 * 1024);
    let seen = |sent: Option<u64>| {
        if sent > Some(MAX_BLOCK as u64 * 4) {
            cancel.cancel();
        }
    };
    let (sent, got) = tokio::join!(send(BufReader::new(a), &mut load, &cancel, seen), inbox.receive("p", BufReader::new(b)));
    assert!(sent == Err(Stop::Canceled) && got.is_none() && d.landed().is_empty());
}

#[tokio::test]
async fn files_that_change_are_noticed() {
    let d = Dirs::new();
    let (a, b) = (d.file("a", MAX_BLOCK * 3), d.file("b", 9));
    let inbox = d.inbox();
    // 传到一半时改过：从头按新的内容传。
    let mut first = load(std::slice::from_ref(&a));
    let _ = through(&inbox, &mut first, MAX_BLOCK as u64 * 2, false).await;
    fs::write(&a, "new").unwrap();
    assert_eq!(deliver(&inbox, &mut first, &CancellationToken::new()).await.0, Ok(()));
    assert_eq!(fs::read_to_string(d.to("a")).unwrap(), "new");
    // 传之前被删掉：说明是哪一个，对方不留东西。
    let mut second = load(&[a, b.clone()]);
    fs::remove_file(b).unwrap();
    let (sent, got) = deliver(&inbox, &mut second, &CancellationToken::new()).await;
    assert!(got.is_none() && sent == Err(Stop::Trouble(Trouble::Unreadable("b".into()))));
    assert_eq!(d.landed(), ["a"]);
}

#[tokio::test]
async fn a_file_rewritten_while_sending_is_not_delivered() {
    let d = Dirs::new();
    let at = d.file("a", MAX_BLOCK * 8);
    let mut load = load(std::slice::from_ref(&at));
    let inbox = d.inbox();
    let (a, b) = duplex(64 * 1024);
    let seen = |sent: Option<u64>| {
        if sent == Some(MAX_BLOCK as u64 * 2) {
            fs::File::options().write(true).open(&at).unwrap().set_modified(UNIX_EPOCH).unwrap();
        }
    };
    let cancel = CancellationToken::new();
    let (sent, got) = tokio::join!(send(BufReader::new(a), &mut load, &cancel, seen), inbox.receive("p", BufReader::new(b)));
    assert!(sent == Err(Stop::Trouble(Trouble::Changed("a".into()))) && got.is_none() && d.landed().is_empty());
}

/// 假装成发送方，照着写。
async fn act(inbox: &Inbox, items: usize, bytes: u64, lines: &[&str]) -> (Option<Received>, String) {
    let (mut a, b): (DuplexStream, _) = duplex(1 << 20);
    let id = crate::pairing::random_id();
    let mut text = format!("{{\"id\":\"{id}\",\"items\":{items},\"bytes\":{bytes}}}\n");
    lines.iter().for_each(|l| text.push_str(l));
    a.write_all(text.as_bytes()).await.unwrap();
    let got = timeout(Duration::from_secs(5), async {
        let mut reply = String::new();
        let (got, read) = tokio::join!(inbox.receive("p", BufReader::new(b)), a.read_to_string(&mut reply));
        read.unwrap();
        (got, reply)
    });
    got.await.expect("应该马上拒绝")
}

#[tokio::test]
async fn hostile_senders_cannot_write_elsewhere() {
    let d = Dirs::new();
    let outside = d.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let file = |path: &str| format!("{{\"type\":\"file\",\"path\":{path},\"size\":0,\"mode\":420,\"modified\":0,\"from\":0}}\n");
    let link = |path: &str| format!("{{\"type\":\"link\",\"path\":{path},\"target\":\"{}\"}}\n", outside.display());
    let folder = |path: &str| format!("{{\"type\":\"folder\",\"path\":{path}}}\n");
    let end = "{\"type\":\"end\"}\n".to_owned();
    let resume = file("[\"a\"]").replace("\"from\":0", "\"from\":5").replace("\"size\":0", "\"size\":9");
    let large = file("[\"a\"]").replace("\"size\":0", "\"size\":3") + "\0\0\0\x09123456789";
    let scripts: Vec<Vec<String>> = vec![
        vec![file("[\"..\",\"a\"]"), end.clone()],
        vec![file("[\"/tmp/a\"]"), end.clone()],
        vec![file("[\"没建过\",\"a\"]"), end.clone()],
        // 先放一个指向外面的替身，再往里写。
        vec![link("[\"x\"]"), file("[\"x\",\"a\"]"), end.clone()],
        vec![link("[\"x\"]"), folder("[\"x\"]"), file("[\"x\",\"a\"]"), end.clone()],
        // 同一个文件写两次，接着写没有传过的，内容比说好的多，数量对不上。
        vec![file("[\"a\"]"), file("[\"a\"]"), end.clone()],
        vec![resume, end.clone()],
        vec![large, end.clone()],
        vec![end.clone()],
    ];
    let inbox = d.inbox();
    for script in scripts {
        let lines: Vec<&str> = script.iter().map(String::as_str).collect();
        let (got, reply) = act(&inbox, lines.len() - 1 + usize::from(lines.len() == 1), 0, &lines).await;
        assert!(got.is_none() && reply.contains("refused"), "{script:?}\n{reply}");
        assert!(d.landed().is_empty() && fs::read_dir(&outside).unwrap().next().is_none(), "{script:?}");
    }
    // 放不下的马上拒绝。
    let (got, reply) = act(&inbox, 1, u64::MAX, &[]).await;
    assert!(got.is_none() && reply.contains("space"), "{reply}");
}

#[tokio::test]
async fn no_permission_is_explained() {
    let d = Dirs::new();
    fs::set_permissions(d.to(""), fs::Permissions::from_mode(0o500)).unwrap();
    let (sent, _) = deliver(&d.inbox(), &mut load(&[d.file("a", 5)]), &CancellationToken::new()).await;
    assert_eq!(sent, Err(Stop::Trouble(Trouble::Refused(Refusal::Denied))));
}

#[tokio::test]
async fn leftovers_are_cleared_but_nothing_else() {
    let d = Dirs::new();
    let old = d.to(&format!("{PREFIX}{}", crate::pairing::random_id()));
    fs::create_dir_all(old.join("a")).unwrap();
    fs::create_dir(d.to(".VNCue-notes")).unwrap();
    fs::write(d.to(&format!("{PREFIX}{}", crate::pairing::random_id())), "file").unwrap();
    deliver(&d.inbox(), &mut load(&[d.file("a", 5)]), &CancellationToken::new()).await.0.unwrap();
    assert!(!old.exists() && d.to(".VNCue-notes").exists() && d.landed().len() == 3);
}

#[tokio::test]
async fn a_partial_parcel_goes_away_when_receiving_stops() {
    let d = Dirs::new();
    let mut load = load(&[d.file("a", MAX_BLOCK * 8)]);
    let inbox = d.inbox();
    let _ = through(&inbox, &mut load, MAX_BLOCK as u64 * 3, false).await;
    inbox.stop(Some("someone else")).await;
    assert_eq!(d.landed().len(), 1);
    inbox.stop(Some("p")).await;
    assert!(d.landed().is_empty());
}
