//! A small, allocation-owned ABI. A command lives in one Rust-owned byte buffer.
//! Output is [u32 JSON length][UTF-8 JSON][2 or 4 tightly packed RGBA planes].
//! Only the worker may access these buffers, between calls, and never after grow.
use engine::session::{Command, Session, View};
use serde_json::{Value, json};
use std::cell::RefCell;

#[derive(Default)]
struct Runtime {
    request: Vec<u8>,
    response: Vec<u8>,
    session: Option<Session>,
}
thread_local! { static ENGINE: RefCell<Runtime> = RefCell::default(); }
const MAX_REQUEST: usize = 16 * 1024 * 1024;

impl Runtime {
    fn apply(&mut self, mode: u32) -> Result<Option<View>, String> {
        let mut export = false;
        if mode == 0 {
            let cmd: Command =
                serde_json::from_slice(&self.request).map_err(|e| format!("Bad command: {e}"))?;
            match cmd {
                Command::Load { program } => self.session = Some(Session::boot(program)?),
                Command::Import { replay } => self.session = Some(Session::import(&replay)?),
                cmd => {
                    export = matches!(cmd, Command::Export);
                    self.session
                        .as_mut()
                        .ok_or("Load a program first")?
                        .begin(cmd)?
                }
            }
        }
        let s = self.session.as_mut().ok_or("No active machine")?;
        if mode == 2 {
            s.pause()
        }
        if !s.quantum(8192)? {
            return Ok(None);
        }
        let mut view = s.view()?;
        if export {
            view.data["replay"] = Value::String(s.export()?)
        }
        Ok(Some(view))
    }
    fn respond(&mut self, view: View) {
        self.response.clear();
        self.response.extend_from_slice(&[0; 4]);
        serde_json::to_writer(&mut self.response, &view.data).unwrap();
        let size = (self.response.len() - 4) as u32;
        self.response[..4].copy_from_slice(&size.to_le_bytes());
        for plane in view.planes {
            self.response.extend_from_slice(&plane)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn reserve(n: usize) -> *mut u8 {
    if n > MAX_REQUEST {
        return std::ptr::null_mut();
    }
    ENGINE.with_borrow_mut(|e| {
        e.request.resize(n, 0);
        e.request.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dispatch(mode: u32) -> usize {
    ENGINE.with_borrow_mut(|e| {
        let view = match e.apply(mode) {
            Ok(Some(v)) => v,
            Ok(None) => return 0,
            Err(err) => View {
                data: json!({"error":err}),
                planes: vec![],
            },
        };
        e.respond(view);
        e.response.as_ptr() as usize
    })
}
