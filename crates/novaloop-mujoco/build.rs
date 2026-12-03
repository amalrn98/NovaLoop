//! Embed the MuJoCo library directory as a run path so that tests and
//! binaries find libmujoco.so without LD_LIBRARY_PATH (Linux only).
fn main() {
    println!("cargo::rerun-if-env-changed=MUJOCO_DYNAMIC_LINK_DIR");
    if cfg!(target_os = "linux") {
        if let Ok(dir) = std::env::var("MUJOCO_DYNAMIC_LINK_DIR") {
            println!("cargo::rustc-link-arg=-Wl,-rpath,{dir}");
        }
    }
}
