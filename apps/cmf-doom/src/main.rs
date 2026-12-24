#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

// The port supplies its own Thumb entry, startup decompressor and relocations.
// Cargo links them at zero with the SDK app.ld for the normal FMC packer.
#[cfg(target_os = "none")]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/doom.s")));

#[cfg(target_os = "none")]
use cmf_wp2_app as _;

#[cfg(all(not(target_os = "none"), not(test)))]
fn main() {
    eprintln!("CMF Doom requires the Watch Pro 2 direct display and memory services.");
}
