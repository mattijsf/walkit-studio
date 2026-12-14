// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure-Rust `.cur`, `.ico`, and animated RIFF `.ani` decoder for `walkit-studio`.

use serde::Serialize;
use walkit::classic::cursor::decode;

use crate::docs_db::db;

#[derive(Debug, Clone, Serialize)]
pub struct DecodedCursorFrameInfo {
    pub width: u32,
    pub height: u32,
    pub hot_x: u32,
    pub hot_y: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecodedCursorStep {
    pub frame_index: usize,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DecodedCursorInfo {
    pub path: String,
    pub byte_len: usize,
    pub is_animated: bool,
    pub frames: Vec<DecodedCursorFrameInfo>,
    pub steps: Vec<DecodedCursorStep>,
    pub classic_slot_file: Option<String>,
    pub classic_slot_window: Option<String>,
    pub classic_slot_desc: Option<String>,
}

pub fn decode_cursor_info(path: &str, bytes: &[u8]) -> Result<DecodedCursorInfo, String> {
    let cur = decode(bytes).ok_or_else(|| {
        "Could not decode cursor. Supported formats: Windows .cur, .ico, and RIFF .ani.".to_string()
    })?;
    if cur.frames.is_empty() {
        return Err("Cursor file contains zero frames.".into());
    }
    let base_lc = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let slot = db().classic_cursor(&base_lc);

    let frames = cur
        .frames
        .iter()
        .map(|f| DecodedCursorFrameInfo {
            width: f.width,
            height: f.height,
            hot_x: f.hot_x,
            hot_y: f.hot_y,
        })
        .collect::<Vec<_>>();
    let steps = cur
        .steps
        .iter()
        .map(|&(frame_index, duration_ms)| DecodedCursorStep {
            frame_index,
            duration_ms,
        })
        .collect::<Vec<_>>();

    Ok(DecodedCursorInfo {
        path: path.to_string(),
        byte_len: bytes.len(),
        is_animated: frames.len() > 1 || steps.len() > 1,
        frames,
        steps,
        classic_slot_file: slot.map(|s| s.file.clone()),
        classic_slot_window: slot.map(|s| s.window.clone()),
        classic_slot_desc: slot.map(|s| s.summary.clone()),
    })
}

pub fn decode_cursor_frame_rgba(bytes: &[u8], frame_index: usize) -> Option<Vec<u8>> {
    let cur = decode(bytes)?;
    let frame = cur.frames.get(frame_index)?;
    let mut rgba = vec![0u8; (frame.width * frame.height * 4) as usize];
    for (i, &px) in frame.argb.iter().enumerate() {
        rgba[i * 4] = ((px >> 16) & 0xff) as u8;
        rgba[i * 4 + 1] = ((px >> 8) & 0xff) as u8;
        rgba[i * 4 + 2] = (px & 0xff) as u8;
        rgba[i * 4 + 3] = ((px >> 24) & 0xff) as u8;
    }
    Some(rgba)
}
