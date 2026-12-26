fn main() {
    println!("cargo:rerun-if-changed=../rustify/src/connect/wire.proto");
    protobuf_codegen::Codegen::new()
        .pure()
        .include("../rustify/src/connect")
        .input("../rustify/src/connect/wire.proto")
        .cargo_out_dir("connect")
        .run_from_script();
}
