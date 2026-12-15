fn main() {
    println!("cargo:rerun-if-changed=mmk.proto");
    let fds = protox::compile(["mmk.proto"], ["."]).expect("compile mmk.proto");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("generate Rust types");
}
