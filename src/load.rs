//! Keeps the computer as busy as a large build does: every processor, the disk, and new programs
//! starting all the time.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

pub struct Load {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Load {
    pub fn start(dir: &Path) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        for _ in 0..cores {
            let stop = stop.clone();
            threads.push(std::thread::spawn(move || {
                let mut x = 1u64;
                while !stop.load(Ordering::Relaxed) {
                    for _ in 0..100_000 {
                        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    }
                    std::hint::black_box(x);
                }
            }));
        }
        for n in 0..2 {
            let (stop, file) = (stop.clone(), dir.join(format!("load-{n}.tmp")));
            threads.push(std::thread::spawn(move || {
                let block = vec![0xA5u8; 4 << 20];
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(mut f) = std::fs::File::create(&file) {
                        for _ in 0..12 {
                            let _ = f.write_all(&block);
                        }
                        let _ = f.sync_all();
                    }
                }
                let _ = std::fs::remove_file(&file);
            }));
        }
        let quit = stop.clone();
        threads.push(std::thread::spawn(move || {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            while !quit.load(Ordering::Relaxed) {
                let _ = std::process::Command::new("cmd.exe")
                    .args(["/c", "exit"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
        }));
        Self { stop, threads }
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
