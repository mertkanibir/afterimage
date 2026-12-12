//! A freestanding RV32IM guest built without the Afterimage assembler.
//! Draw one quadrant of a diffraction pattern and reflect its stores.
#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::ptr::write_volatile;

global_asm!(
    ".section .text.start,\"ax\"",
    ".global _start",
    "_start:",
    "lui sp, 0x80",
    "call draw",
    "ebreak"
);

const WIDTH: usize = 160;
const HEIGHT: usize = 100;
const FRAMEBUFFER: *mut u32 = 0x80000 as *mut u32;
const PRESENT: *mut u32 = 0xff000 as *mut u32;

// Packed AABBGGRR words arrive as RGBA bytes in little-endian memory.
#[unsafe(no_mangle)]
static COLORS: [u32; 16] = [
    0xff1a0d08, 0xff2e190b, 0xff402712, 0xff624421, 0xff978f36, 0xffc5d154, 0xfff3fac2, 0xffd6eeff,
    0xff76c8ff, 0xff4b98f2, 0xff465ac6, 0xff463579, 0xff362047, 0xff271330, 0xff201124, 0xff1a0d15,
];

#[unsafe(no_mangle)]
pub extern "C" fn draw() {
    for y in 0..HEIGHT / 2 {
        for x in 0..WIDTH / 2 {
            let u = WIDTH / 2 - x;
            let v = HEIGHT / 2 - y;
            let radius = (u * u + v * v) >> 6;
            let interference = (u * v) >> 5;
            let color = COLORS[(radius ^ interference) & 15];
            let top = y * WIDTH;
            let bottom = (HEIGHT - 1 - y) * WIDTH;
            let mirror = WIDTH - 1 - x;
            // SAFETY: Each index is in the 160 x 100 mapped device aperture.
            unsafe {
                write_volatile(FRAMEBUFFER.add(top + x), color);
                write_volatile(FRAMEBUFFER.add(top + mirror), color);
                write_volatile(FRAMEBUFFER.add(bottom + x), color);
                write_volatile(FRAMEBUFFER.add(bottom + mirror), color);
            }
        }
    }
    // SAFETY: The board defines this word as the presentation device.
    unsafe { write_volatile(PRESENT, 1) }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        // SAFETY: EBREAK hands control to the simulator.
        unsafe { asm!("ebreak") }
    }
}
