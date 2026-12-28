//! PTY lifetime belongs to the registry, independent of any controller.
use anyhow::{ensure, Context, Result};
use grove_terminal::{GroveTerm, PtyHandle};
use portable_pty::CommandBuilder;
use std::{
    io::Write,
    sync::mpsc::{sync_channel, SyncSender, TrySendError},
};

pub struct Terminal {
    pub screen: GroveTerm,
    pty: PtyHandle,
    input: SyncSender<Vec<u8>>,
    pub agent: grove_core::agent::Agent,
    pub additional_roots: Vec<String>,
    _bundle: Option<grove_core::multi_root::SymlinkBundle>,
    pub exit: Option<u32>,
}

impl Terminal {
    pub fn apply_environment(command: &mut CommandBuilder) {
        if let Some(env) = grove_core::env_path::session_environment() {
            command.env_clear();
            for (key, value) in env.iter() {
                command.env(key, value);
            }
        }
    }

    pub fn spawn(command: CommandBuilder, cwd: &str) -> Result<Self> {
        Self::launch(command, cwd, grove_core::agent::Agent::Terminal, Vec::new())
    }

    pub fn launch(
        mut command: CommandBuilder,
        cwd: &str,
        agent: grove_core::agent::Agent,
        additional_roots: Vec<String>,
    ) -> Result<Self> {
        Self::apply_environment(&mut command);
        let bundle = (!additional_roots.is_empty())
            .then(|| grove_core::multi_root::SymlinkBundle::create(&additional_roots))
            .transpose()?;
        if let Some(dir) = &bundle {
            command.env("GROVE_MULTI_ROOT", dir.path());
        }
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        // A foreground program can stop reading the slave indefinitely. Bound
        // pending input per terminal and never wait for it on the owner thread.
        let mut pty = PtyHandle::spawn(command, 24, 80)?;
        let mut writer = pty.take_writer().context("PTY input unavailable")?;
        let (input, rx) = sync_channel::<Vec<u8>>(8);
        std::thread::Builder::new()
            .name("grove-pty-input".into())
            .spawn(move || {
                for bytes in rx {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            pty,
            input,
            screen: GroveTerm::new(24, 80),
            agent,
            additional_roots,
            _bundle: bundle,
            exit: None,
        })
    }

    /// Wait for the shell to exit before removing its checkout.
    pub fn terminate_and_wait(self) -> std::io::Result<()> {
        self.pty.terminate_and_wait()
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(self.exit.is_none(), "Terminal exited");
        ensure!(bytes.len() <= 64 * 1024, "Input too large");
        self.input
            .try_send(bytes.to_vec())
            .map_err(|error| match error {
                TrySendError::Full(_) => {
                    anyhow::anyhow!("Terminal input is full. Wait for the process to read.")
                }
                TrySendError::Disconnected(_) => anyhow::anyhow!("Terminal input closed"),
            })?;
        Ok(())
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        ensure!(
            rows > 0 && cols > 0 && u32::from(rows) * u32::from(cols) <= 80_000,
            "Invalid terminal dimensions"
        );
        self.pty.resize(rows, cols)?;
        self.screen.resize(rows, cols);
        Ok(())
    }

    pub fn poll(&mut self) -> bool {
        // Bound each turn so a noisy child cannot starve the other sessions.
        let mut changed = false;
        for _ in 0..8 {
            let Ok(bytes) = self.pty.receiver().try_recv() else {
                break;
            };
            self.screen.process(&bytes);
            let reply = self.screen.take_responses();
            if !reply.is_empty() {
                let _ = self.write(&reply);
            }
            changed = true;
        }
        if self.exit.is_none() {
            self.exit = self.pty.exit_code().ok().flatten();
            changed |= self.exit.is_some();
        }
        changed
    }
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn nonreading_slave_cannot_block_input_dispatch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut command = CommandBuilder::new("/bin/sh");
        command.args(["-c", "stty raw -echo && touch ready && exec sleep 3"]);
        let mut terminal = Terminal::spawn(command, dir.path().to_str().context("Path")?)?;
        let end = Instant::now() + Duration::from_secs(5);
        while !dir.path().join("ready").exists() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        let start = Instant::now();
        let chunk = vec![b'x'; 64 * 1024];
        terminal.write(&chunk)?;
        assert!((0..20).any(|_| terminal.write(&chunk).is_err()));
        terminal.poll();
        terminal.resize(30, 90)?;
        assert!(start.elapsed() < Duration::from_secs(1));
        Ok(())
    }
}
