#[cfg(not(target_arch="arm"))]
fn paint(dst: &mut [u16], color: u16) {dst.fill(color)}
#[cfg(target_arch="arm")]
// Paint short glyph runs without a bulk fill call. Larger spans use
// aligned words and one 16-pixel loop, including the 2/4/8-pixel tail.
#[inline(never)]
fn paint(dst: &mut [u16], color: u16) {
    let n = dst.len();
    if n < 4 {
        for pixel in dst { *pixel = color; }
        return;
    }
    let ptr = dst.as_mut_ptr();
    let word = color as u32 * 0x10001;
    // SAFETY: ptr starts halfword aligned. The leading pixel aligns
    // the word stores. The remainder comes from the low four count
    // bits and the loop writes exactly floor(remaining / 16) blocks.
    unsafe {
        core::arch::asm!(
            "tst {ptr}, #2",
            "beq 2f",
            "strh r2, [{ptr}], #2",
            "subs {n}, #1",
            "2:",
            "mov r3, r2", "mov r4, r2", "mov r5, r2",
            "cmp {n}, #16", "blo 4f",
            "3:",
            "stmia {ptr}!, {{r2-r5}}", "stmia {ptr}!, {{r2-r5}}",
            "subs {n}, #16", "cmp {n}, #16", "bhs 3b",
            "4:",
            "tst {n}, #8", "it ne", "stmiane {ptr}!, {{r2-r5}}",
            "tst {n}, #4", "it ne", "stmiane {ptr}!, {{r2-r3}}",
            "tst {n}, #2", "it ne", "strne r2, [{ptr}], #4",
            "tst {n}, #1", "it ne", "strhne r2, [{ptr}]",
            ptr=inout(reg) ptr=>_, n=inout(reg) n=>_,
            in("r2") word, out("r3") _,out("r4") _,out("r5") _, options(nostack)
        )
    }
}
