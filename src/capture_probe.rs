use std::thread;
use std::time::{Duration, Instant};
use hyprshell_exec_lib::wayland_capture::CaptureManager;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output_dir = std::env::args().nth(1).unwrap_or_else(|| "/tmp/hypr-switch-captures".to_string());
    std::fs::create_dir_all(&output_dir)?;
    let mut mgr = CaptureManager::new()?;
    let start = Instant::now();
    let deadline = start + Duration::from_secs(5);
    let mut count = 0;
    while Instant::now() < deadline {
        mgr.dispatch_pending()?;
        let _ = mgr.drain_new()?;
        let ids = mgr.capture_ids();
        for id in ids {
            if !mgr.is_ready(&id) { continue; }
            let Some(client) = mgr.client_id(&id) else { continue; };
            let frame = mgr.take_output(&id)?;
            let stride = frame.stride as usize;
            let len = stride * frame.height as usize;
            let mut bytes = vec![0u8; len];
            let mut offset = 0usize;
            while offset < len {
                let n = unsafe { libc::pread(frame.fd.as_raw_fd(), bytes[offset..].as_mut_ptr().cast(), len-offset, offset as libc::off_t) };
                if n <= 0 { break; }
                offset += n as usize;
            }
            if offset != len { eprintln!("client={client:x} dmabuf read failed offset={offset} expected={len} err={:?}", std::io::Error::last_os_error()); continue; }
            let ppm_path = format!("{output_dir}/{client:x}.ppm");
            let mut ppm = Vec::with_capacity((frame.width * frame.height * 3) as usize + 64);
            ppm.extend_from_slice(format!("P6\n{} {}\n255\n", frame.width, frame.height).as_bytes());
            for row in bytes.chunks_exact(stride).take(frame.height as usize) {
                for px in row.chunks_exact(4).take(frame.width as usize) { ppm.extend_from_slice(&[px[2], px[1], px[0]]); }
            }
            std::fs::write(&ppm_path, ppm)?;
            println!("client={client:x} size={}x{} fourcc={:#x} file={ppm_path}", frame.width, frame.height, frame.fourcc);
            count += 1;
        }
        if count > 0 { break; }
        thread::sleep(Duration::from_millis(10));
    }
    if count == 0 { return Err("no capture frame received".into()); }
    Ok(())
}
