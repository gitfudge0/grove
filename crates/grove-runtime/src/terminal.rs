//! PTY lifetime belongs to the registry, independent of any controller.
use anyhow::{ensure, Result};
use grove_terminal::{GroveTerm, PtyHandle};
use portable_pty::CommandBuilder;

pub struct Terminal {
    pub screen: GroveTerm,
    pty: PtyHandle,
    pub exit: Option<u32>,
}

impl Terminal {
    pub fn spawn(mut command: CommandBuilder, cwd: &str) -> Result<Self> {
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        Ok(Self {
            pty: PtyHandle::spawn(command, 24, 80)?,
            screen: GroveTerm::new(24, 80),
            exit: None,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(self.exit.is_none(), "Terminal exited");
        ensure!(bytes.len() <= 64 * 1024, "Input too large");
        self.pty.write(bytes)?;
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
                let _ = self.pty.write(&reply);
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
