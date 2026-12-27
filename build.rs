use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=resources/boarddesk.ico");
    let rc_path = if env::var("CARGO_FEATURE_OFFLINE").is_ok() {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let rc_src =
            fs::read_to_string("resources/app.rc").expect("failed to read resources/app.rc");
        let patched = rc_src
            .replace(
                "VALUE \"CompanyName\", \"deku\"",
                "VALUE \"CompanyName\", \"Local Tools\"",
            )
            .replace(
                "VALUE \"LegalCopyright\", \"Copyright (c) 2026 deku\"",
                "VALUE \"LegalCopyright\", \"MIT License\"",
            );
        fs::copy("resources/boarddesk.ico", out_dir.join("boarddesk.ico"))
            .expect("failed to copy boarddesk.ico");
        let tmp_rc = out_dir.join("app_offline.rc");
        fs::write(&tmp_rc, patched).expect("failed to write patched app_offline.rc");
        tmp_rc
    } else {
        PathBuf::from("resources/app.rc")
    };
    embed_resource::compile(rc_path, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
