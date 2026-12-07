// 把图标、清单、版本信息编译进 exe。版本号只在根 Cargo.toml 里维护。
fn main() {
    for f in ["qingdian.rc", "qingdian.manifest", "../../assets/icons/app.ico"] {
        println!("cargo:rerun-if-changed={f}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let part = |k: &str| std::env::var(format!("CARGO_PKG_VERSION_{k}")).unwrap();
    let (a, b, c) = (part("MAJOR"), part("MINOR"), part("PATCH"));
    let macros = [format!("VER_A={a}"), format!("VER_B={b}"), format!("VER_C={c}")];
    embed_resource::compile("qingdian.rc", &macros).manifest_required().expect("资源编译失败");
}
