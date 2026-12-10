fn main() -> Result<(), Box<dyn std::error::Error>> {
    let files = ["proto/mmk.proto"];
    for f in files {
        println!("cargo:rerun-if-changed={f}");
    }
    let fds = protox::compile(files, ["proto"])?;
    // Maps as BTreeMap: Debug output and encoded bytes follow key order, the same for the same data (a HashMap
    // writes its entries in an order that changes from run to run). The wire format is the same.
    prost_build::Config::new()
        .btree_map(["."])
        .compile_fds(fds)?;
    Ok(())
}
