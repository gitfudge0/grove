//! Offscreen fallback for hosts with no active Grove window. Only the trusted
//! shell is a file. Author HTML runs in an opaque-origin, script-only frame.
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:; connect-src 'none'; frame-src 'none'; child-src 'none'; worker-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'";

fn shell(html: &str, width: u32, height: u32) -> String {
    // srcdoc inherits the outer CSP. In particular, an author script can't
    // replace its own frame with a file or network document. Set the policy
    // before even the first byte of author markup and never allow same-origin.
    // Shared workflow documents own their typography and palette. Custom
    // visuals use the default Grove theme even on hosts without user fonts.
    let defaults = if html.contains("grove-document-layout") {
        String::new()
    } else {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        format!(
            "@font-face{{font-family:'DM Sans';src:url(data:font/ttf;base64,{})}}\
             @font-face{{font-family:'JetBrains Mono';src:url(data:font/ttf;base64,{})}}\
             :where(html){{background:var(--grove-bg);color:var(--grove-fg);font:var(--grove-body) var(--grove-font)}}\
             :where(body){{margin:0;min-height:100vh}} :where(code,pre,kbd,samp){{font-family:'JetBrains Mono',monospace}}",
            STANDARD.encode(include_bytes!("../../../assets/fonts/DMSans-Regular.ttf")),
            STANDARD.encode(include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf")),
        )
    };
    let document = format!(
        r#"<!doctype html><meta charset=utf-8><style>
:where(html){{--grove-bg:#111;--grove-fg:#f7f7f8;--grove-muted:#aaaab2;--grove-surface:#232327;--grove-border:#34343a;--grove-font:'DM Sans',sans-serif;--grove-body:13px;--grove-title:20px;--grove-display:32px;--grove-info:#79a9e8;--grove-success:#78d98b;--grove-warning:#e0ad63;--grove-gap:8px;--grove-section:20px;--grove-radius:6px}}
{defaults}
*,*::before,*::after{{animation:none!important;transition:none!important;scroll-behavior:auto!important}}
</style><script>(()=>{{
addEventListener('load',async()=>{{
  if(document.fonts.status==="loading")await document.fonts.ready;
  // A hidden frame can receive zero animation ticks under Chromium's virtual
  // clock. Flush the two initial layout frames used by grove:initial-view.
  const frame=window.requestAnimationFrame, cancel=window.cancelAnimationFrame;
  let callbacks=new Map(), nextId=-1;
  window.requestAnimationFrame=fn=>{{callbacks.set(--nextId,fn);return nextId}};
  window.cancelAnimationFrame=id=>{{if(!callbacks.delete(id))cancel.call(window,id)}};
  dispatchEvent(new Event('grove:activate-view'));
  for(let i=0;i<2;i++){{
    const pending=callbacks;
    callbacks=new Map();
    for(const fn of pending.values())fn(performance.now());
  }}
  window.requestAnimationFrame=frame;
  window.cancelAnimationFrame=cancel;
  for(const fn of callbacks.values())requestAnimationFrame(fn);
}},{{once:true}});
}})();</script>{html}"#
    );
    // Layout the empty frame first. Chromium can otherwise start srcdoc at
    // 0 × 0 or its default window size before applying --window-size.
    let escaped = document.replace('&', "&amp;").replace('"', "&quot;");
    format!(
        r#"<!doctype html><meta charset=utf-8><meta http-equiv="Content-Security-Policy" content="{CSP}"><meta http-equiv="x-dns-prefetch-control" content="off"><style>body{{margin:0}}iframe{{display:block;border:0;width:{width}px;height:{height}px}}</style><iframe sandbox="allow-scripts" referrerpolicy="no-referrer" data-srcdoc="{escaped}"></iframe><script>const frame=document.querySelector('iframe');frame.getBoundingClientRect();frame.srcdoc=frame.dataset.srcdoc</script>"#
    )
}

fn browser() -> Result<Command, String> {
    // Do not search PATH or use shell associations. A checkout may supply its
    // own binaries. Keep Chromium's own OS sandbox enabled on every platform.
    let candidates: &[&str] = &[
        #[cfg(target_os = "linux")]
        "/usr/bin/chromium",
        #[cfg(target_os = "linux")]
        "/usr/bin/chromium-browser",
        #[cfg(target_os = "linux")]
        "/usr/bin/google-chrome",
        #[cfg(target_os = "macos")]
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        #[cfg(target_os = "macos")]
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        #[cfg(windows)]
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        #[cfg(windows)]
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ];
    let executable = candidates
        .iter()
        .copied()
        .find(|path| Path::new(path).is_file())
        .ok_or("Headless capture needs a system Chromium browser")?;
    #[cfg(target_os = "linux")]
    {
        // Fail closed if the host disables network namespace isolation.
        let mut command = Command::new("/usr/bin/unshare");
        command.args(["--user", "--map-current-user", "--net", executable]);
        Ok(command)
    }
    #[cfg(not(target_os = "linux"))]
    Ok(Command::new(executable))
}

fn run(command: &mut Command) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Cannot launch isolated capture: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("Isolated screenshot renderer failed".into()),
            Ok(None) if started.elapsed() < Duration::from_secs(12) => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                #[cfg(unix)]
                // SAFETY: the child owns a private process group and has not been reaped.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err("Screenshot renderer timed out".into());
            }
        }
    }
}

pub(crate) fn capture(html: &str, width: u32, height: u32) -> Result<Vec<u8>, String> {
    if !(1..=1600).contains(&width) || !(1..=2000).contains(&height) {
        return Err("Invalid screenshot dimensions".into());
    }
    let mut command = browser()?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = temp.path();
    let source = root.join("capture.html");
    let output = root.join("capture.png");
    fs::write(&source, shell(html, width, height)).map_err(|e| e.to_string())?;
    let url = url::Url::from_file_path(&source).map_err(|()| "Invalid capture location")?;
    #[cfg(unix)]
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root);
    command
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "--headless",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-background-networking",
            "--disable-sync",
            "--disable-component-update",
            "--disable-gpu",
            "--disable-quic",
            "--host-resolver-rules=MAP * ~NOTFOUND",
            "--proxy-server=http://127.0.0.1:0",
            "--proxy-bypass-list=<-loopback>",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--force-prefers-reduced-motion",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            "--run-all-compositor-stages-before-draw",
            "--virtual-time-budget=1800",
        ])
        .arg(format!(
            "--user-data-dir={}",
            root.join("profile").display()
        ))
        .arg(format!("--window-size={width},{height}"))
        .arg(format!("--screenshot={}", output.display()))
        .arg(url.as_str());
    run(&mut command)?;
    let len = fs::metadata(&output)
        .map_err(|_| "Renderer returned no screenshot")?
        .len();
    if len > 16 * 1024 * 1024 {
        return Err("Screenshot exceeded capture limit".into());
    }
    fs::read(output).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_markup_stays_in_the_sandbox() {
        let doc = shell(
            r#""></iframe><script>parent.bad()</script>&quot;"#,
            320,
            160,
        );
        assert!(doc.contains(r#"sandbox="allow-scripts""#));
        assert!(doc.contains("srcdoc=\"<!doctype html>"));
        assert!(doc.contains("&quot;></iframe><script>parent.bad()</script>&amp;quot;"));
        assert!(doc.contains("frame-src 'none'"));
        assert!(doc.contains("connect-src 'none'"));
    }

    #[test]
    #[ignore = "requires a system Chromium browser and isolated capture support"]
    fn captures_activated_document_without_a_desktop() {
        let html = r#"<!doctype html><style>html{background:red}</style><script>
        addEventListener("grove:activate-view",()=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
          if (window.innerWidth===320 && window.innerHeight===160 && self.origin==='null')
            document.documentElement.style.background='lime';
        })));</script>"#;
        let png = capture(html, 320, 160).unwrap();
        let pixels = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(pixels.dimensions(), (320, 160));
        assert_eq!(pixels.get_pixel(100, 80).0, [0, 255, 0]);
    }
}
