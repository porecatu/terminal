// SPDX-License-Identifier: GPL-3.0-or-later

//! ADR-0121: on Unix the tab's tree is counted and killed by the scan alone,
//! which also reaches what left the shell's process group (`setsid`, `nohup
//! … & disown`). `sh` has no job control here, so `setsid` does not fork and
//! the sleep stays a descendant; a `setsid` that forks orphans its child
//! before the tab closes, the residual blind spot of ADR-0121. A separate test binary: the thread tests in `job.rs` assume
//! the test process has no children.

#![cfg(target_os = "linux")]

use std::io::Write;
use std::time::{Duration, Instant};

use porecatu_pty::{PtySize, SpawnConfig, spawn};

/// Alive and not a zombie (a killed child stays a zombie until reaped).
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(") ")
            .is_some_and(|(_, rest)| !rest.starts_with('Z'))
    })
}

fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn closing_kills_detached_descendants_and_spares_the_root() {
    let pids_file = std::env::temp_dir().join(format!("porecatu-tree-{}", std::process::id()));
    let (mut handle, group) = spawn(SpawnConfig {
        program: Some("/bin/sh".to_string()),
        args: Vec::new(),
        env: Vec::new(),
        cwd: None,
        size: PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        },
    })
    .expect("spawn");
    let group = group.expect("a ProcessGroup outside Windows too");

    let reader = handle.reader().expect("reader");
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut buf = [0u8; 4096];
        while matches!(std::io::Read::read(&mut reader, &mut buf), Ok(n) if n > 0) {}
    });
    let mut writer = handle.writer().expect("writer");
    let f = pids_file.display();
    writeln!(
        writer,
        "nohup sleep 300 >/dev/null 2>&1 & echo $! > {f}; \
         setsid sleep 301 & echo $! >> {f}; sleep 302 & echo $! >> {f}"
    )
    .expect("write");
    writer.flush().expect("flush");

    wait_for("the shell and its three sleeps", || {
        group.process_count() == 4
    });
    let pids: Vec<u32> = std::fs::read_to_string(&pids_file)
        .expect("pids file")
        .lines()
        .map(|line| line.trim().parse().expect("pid"))
        .collect();
    let _ = std::fs::remove_file(&pids_file);
    assert_eq!(pids.len(), 3, "{pids:?}");

    group.clone().kill_tree();

    wait_for("every descendant dead", || {
        pids.iter().all(|&pid| !running(pid))
    });
    // The root is the PTY's to kill (ADR-0033 §2): the scan spares it.
    assert!(running(group.root_pid()), "kill_tree must spare the shell");
    // The dead stay zombies until the shell reaps them at its next prompt.
    writeln!(writer).expect("write");
    writer.flush().expect("flush");
    wait_for("the shell alone", || group.process_count() == 1);

    handle.kill().ok();
}
