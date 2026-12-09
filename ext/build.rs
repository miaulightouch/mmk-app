fn main() -> Result<(), Box<dyn std::error::Error>> {
    let files = ["proto/ext.proto"];
    for f in files.iter().chain(&["../proto/proto/mmk.proto"]) {
        println!("cargo:rerun-if-changed={f}");
    }
    let fds = protox::compile(files, ["proto", "../proto/proto"])?;
    // The core's messages are mmk-proto's own types, not copies.
    prost_build::Config::new()
        .extern_path(".mmk.v1", "::mmk_proto::v1")
        .compile_fds(fds)?;
    Ok(())
}
