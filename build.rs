fn main() {
    embed_resource::compile("desktop-pet.rc", embed_resource::NONE)
        .manifest_required()
        .expect("failed to embed app.manifest as RT_MANIFEST");
    println!("cargo:rerun-if-changed=desktop-pet.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=desktop-pet.ico");
}
