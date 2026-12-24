//! Bounded terminal frames. Color indices remain palette-relative until paint.
//! Run lengths keep whitespace and solid-color blocks inexpensive to poll.
use base64::{engine::general_purpose::STANDARD, Engine};
use grove_terminal::{Cell, GroveTerm, Snapshot, TermColor};
use serde::{Deserialize, Serialize};

const MAX_CELLS: usize = 80_000;
const MAX_BYTES: usize = 768 * 1024;
const RUN: usize = 14; // u16 count, u32 Unicode scalar + flags, u32 foreground and background

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TerminalFrame {
    pub rows: u16,
    pub cols: u16,
    pub cursor: (u16, u16, bool),
    pub history: usize,
    pub offset: usize,
    #[serde(default)]
    mouse: Option<u8>,
    cells: String,
}

fn pack(color: TermColor) -> u32 {
    match color {
        TermColor::Default => 0,
        TermColor::Ansi(i) => u32::from_be_bytes([1, 0, 0, i]),
        TermColor::Rgb(r, g, b) => u32::from_be_bytes([2, r, g, b]),
    }
}
fn unpack(code: u32) -> Option<TermColor> {
    match code.to_be_bytes() {
        [0, 0, 0, 0] => Some(TermColor::Default),
        [1, 0, 0, i] => Some(TermColor::Ansi(i)),
        [2, r, g, b] => Some(TermColor::Rgb(r, g, b)),
        _ => None,
    }
}

impl TerminalFrame {
    pub(super) fn tmux(name: &str, rows: u16, cols: u16, offset: usize) -> Option<Self> {
        if rows == 0 || cols == 0 || usize::from(rows) * usize::from(cols) > MAX_CELLS {
            return None;
        }
        let (history, offset, output) = grove_core::tmux::capture_history(name, rows, offset)?;
        if offset == 0 {
            return None;
        }
        // tmux emits a linefeed after every captured row. Inject carriage
        // returns, omitting the final newline so the first row stays visible.
        let mut term = GroveTerm::new(rows, cols);
        for (i, line) in output
            .split(|b| *b == b'\n')
            .take(rows as usize)
            .enumerate()
        {
            if i > 0 {
                term.process(b"\r\n");
            }
            term.process(line);
        }
        let mut frame = Self::capture(&term, 0)?;
        frame.history = history;
        frame.offset = offset;
        frame.cursor.2 = true;
        Some(frame)
    }

    pub(crate) fn capture(term: &GroveTerm, offset: usize) -> Option<Self> {
        let (rows, cols) = term.size();
        if usize::from(rows) * usize::from(cols) > MAX_CELLS {
            return None;
        }
        let history = term.history_size();
        let offset = offset.min(history);
        let grid = term.viewport(offset);
        let mut buf = Vec::new();
        for run in grid.cells.chunk_by(|a, b| a == b) {
            for part in run.chunks(u16::MAX as usize) {
                let cell = &part[0];
                let code =
                    cell.c as u32 | (u32::from(cell.bold) << 31) | (u32::from(cell.inverse) << 30);
                buf.extend((part.len() as u16).to_le_bytes());
                buf.extend(code.to_le_bytes());
                buf.extend(pack(cell.fg).to_le_bytes());
                buf.extend(pack(cell.bg).to_le_bytes());
                if buf.len() > MAX_BYTES {
                    return None;
                }
            }
        }
        let (r, c, hidden) = term.cursor();
        let row = (r as usize)
            .saturating_sub(term.display_offset())
            .saturating_add(offset);
        Some(Self {
            rows,
            cols,
            history,
            offset,
            cursor: (
                row.min(rows as usize) as u16,
                c,
                hidden || row >= rows as usize,
            ),
            mouse: (offset == 0 && term.mouse_mode() != grove_terminal::MouseMode::None).then(
                || match term.encoding() {
                    grove_terminal::MouseEncoding::Default => 0,
                    grove_terminal::MouseEncoding::Utf8 => 1,
                    grove_terminal::MouseEncoding::Sgr => 2,
                },
            ),
            cells: STANDARD.encode(buf),
        })
    }

    pub(crate) fn mouse_encoding(&self) -> Option<grove_terminal::MouseEncoding> {
        use grove_terminal::MouseEncoding;
        match self.mouse? {
            0 => Some(MouseEncoding::Default),
            1 => Some(MouseEncoding::Utf8),
            2 => Some(MouseEncoding::Sgr),
            _ => None,
        }
    }
    pub(crate) fn decode(&self) -> Option<Snapshot> {
        let count = usize::from(self.rows) * usize::from(self.cols);
        if count == 0
            || count > MAX_CELLS
            || self.offset > self.history
            || self.history > u32::MAX as usize
        {
            return None;
        }
        let bytes = STANDARD.decode(&self.cells).ok()?;
        if bytes.len() > MAX_BYTES || !bytes.len().is_multiple_of(RUN) {
            return None;
        }
        let mut cells = Vec::with_capacity(count);
        for run in bytes.as_chunks::<RUN>().0 {
            let n = u16::from_le_bytes(run[0..2].try_into().ok()?) as usize;
            if n == 0 || n + cells.len() > count {
                return None;
            }
            let code = u32::from_le_bytes(run[2..6].try_into().ok()?);
            let cell = Cell {
                c: char::from_u32(code & 0x3fff_ffff)?,
                fg: unpack(u32::from_le_bytes(run[6..10].try_into().ok()?))?,
                bg: unpack(u32::from_le_bytes(run[10..14].try_into().ok()?))?,
                bold: code & (1 << 31) != 0,
                inverse: code & (1 << 30) != 0,
            };
            cells.resize(cells.len() + n, cell);
        }
        (cells.len() == count).then_some(Snapshot {
            rows: self.rows,
            cols: self.cols,
            cells,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colored_grid_and_scrollback_are_independent_of_host_view() {
        let mut term = GroveTerm::new(3, 30);
        term.process(b"one\r\ntwo\r\nthree\r\n\x1b[1;7;31;48;2;20;40;80mtest");
        let live = term.snapshot();
        let cursor = term.cursor();
        term.scroll_to(1);
        let old = term.snapshot();
        assert_ne!(live, old);
        let frame = TerminalFrame::capture(&term, 0).unwrap();
        assert_eq!(frame.decode().unwrap(), live);
        assert_eq!(frame.cursor, cursor);
        assert_eq!(
            TerminalFrame::capture(&term, 1).unwrap().decode().unwrap(),
            old
        );
        assert_eq!(term.display_offset(), 1);
        assert_eq!(term.snapshot(), old);
        let mut invalid = frame.clone();
        invalid.cells.push('=');
        assert!(invalid.decode().is_none());
        invalid = frame;
        invalid.rows = 0;
        assert!(invalid.decode().is_none());
    }
}
